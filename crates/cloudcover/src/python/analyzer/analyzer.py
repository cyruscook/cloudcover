"""Find low-level boto3 client calls without loading the analyzed source."""

import ast
import tokenize
from collections import namedtuple


_Binding = namedtuple(
    "_Binding", "kind service method api_version module_paths", defaults=(None,) * 4,
)
_BOTO3 = _Binding("boto3")
_SESSION_MODULE = _Binding("session module")
_SESSION_FACTORY = _Binding("session factory")
_CLIENT_FACTORY = _Binding("client factory")
_RESOURCE_FACTORY = _Binding("resource factory")
_SESSION = _Binding("session")
_UNCERTAIN = _Binding("uncertain")
_UNSUPPORTED = _Binding("unsupported")
_PROJECT_CLIENT = _Binding("project client")
_PROJECT_METHOD = _Binding("project client method")

_IMPORTS = {
    "boto3": _BOTO3,
    "boto3.session": _SESSION_MODULE,
}
_MEMBERS = {
    _BOTO3: {
        "client": _CLIENT_FACTORY,
        "resource": _RESOURCE_FACTORY,
        "Session": _SESSION_FACTORY,
        "session": _SESSION_MODULE,
    },
    _SESSION_MODULE: {"Session": _SESSION_FACTORY},
    _SESSION: {"client": _CLIENT_FACTORY, "resource": _RESOURCE_FACTORY},
}


def _merge(values):
    first, *rest = values
    if all(value == first for value in rest):
        return first
    modules = [value.module_paths for value in values if value and value.module_paths]
    if modules and all(value in (None, _UNSUPPORTED) or value.module_paths for value in values):
        return _Binding("project module", module_paths=frozenset().union(*modules))
    if all(value is None or value == _UNSUPPORTED for value in values):
        return _UNSUPPORTED
    return _UNCERTAIN


def _merge_bindings(paths):
    return {
        name: _merge([path.get(name) for path in paths])
        for name in set().union(*paths)
    }


def _import_parts(name, level, package):
    parts = tuple(name.split(".")) if name else ()
    if not level:
        return parts
    if package is None:
        return None
    directories, root_is_package = package
    if level > len(directories) + root_is_package:
        return None
    return directories[:len(directories) - level + 1] + parts


def _is_boto3(value):
    return value not in (None, _UNSUPPORTED) and not value.module_paths


class _LocalNames(ast.NodeVisitor):
    """Collect names Python considers local even before they are assigned."""

    def __init__(self):
        self.locals = set()
        self.globals = set()
        self.nonlocals = set()

    def visit_Name(self, node):
        if not isinstance(node.ctx, ast.Load):
            self.locals.add(node.id)

    def visit_Import(self, node):
        for alias in node.names:
            self.locals.add(alias.asname or alias.name.split(".")[0])

    visit_ImportFrom = visit_Import

    def visit_Global(self, node):
        self.globals.update(node.names)

    def visit_Nonlocal(self, node):
        self.nonlocals.update(node.names)

    def visit_FunctionDef(self, node):
        self.locals.add(node.name)
        for expression in _function_definition_expressions(node):
            self.visit(expression)

    visit_AsyncFunctionDef = visit_FunctionDef

    def visit_ClassDef(self, node):
        self.locals.add(node.name)
        for expression in [*node.decorator_list, *node.bases, *node.keywords]:
            self.visit(expression)

    def visit_Lambda(self, node):
        for expression in _argument_defaults(node.args):
            self.visit(expression)

    def visit_ExceptHandler(self, node):
        if node.name:
            self.locals.add(node.name)
        self.generic_visit(node)

    def visit_MatchAs(self, node):
        if node.name:
            self.locals.add(node.name)
        self.generic_visit(node)

    visit_MatchStar = visit_MatchAs

    def visit_MatchMapping(self, node):
        if node.rest:
            self.locals.add(node.rest)
        self.generic_visit(node)

    def visit_comprehension(self, node):
        self.visit(node.iter)
        for condition in node.ifs:
            self.visit(condition)


def _argument_names(args):
    yield from [*args.posonlyargs, *args.args, *args.kwonlyargs]
    if args.vararg:
        yield args.vararg
    if args.kwarg:
        yield args.kwarg


def _argument_defaults(args):
    return [*args.defaults, *(value for value in args.kw_defaults if value is not None)]


def _function_definition_expressions(node):
    yield from node.decorator_list
    yield from _argument_defaults(node.args)
    for argument in _argument_names(node.args):
        if argument.annotation is not None:
            yield argument.annotation
    if node.returns is not None:
        yield node.returns


class _Analyzer(ast.NodeVisitor):
    def __init__(self, result, bindings=None, class_parent=None, module=None):
        self.result = result
        self.bindings = {} if bindings is None else bindings
        self.class_parent = class_parent
        self.module = module
        self.external = set()
        self.deferred = []
        self.writes = []
        self.imports = set()
        self.project_clients = {}
        self.package = None

    def _diagnostic(self, node, message):
        if self.result is None:
            return
        self.result["diagnostics"].append({
            "lineno": node.lineno,
            "col_offset": node.col_offset,
            "message": message,
        })

    def _escape(self, node, value):
        if _is_boto3(value):
            self._diagnostic(node, "boto3 value used indirectly cannot be analyzed statically")

    def _visit_block(self, statements):
        for statement in statements:
            self.visit(statement)

    def _bind(self, name, value, node):
        if name in self.external:
            previous = self.bindings.get(name)
            if _is_boto3(value) or _is_boto3(previous):
                self._diagnostic(node, "boto3 value written to a global or nonlocal name")
        self._store(name, value)

    def _store(self, name, value):
        for writes in self.writes:
            writes.setdefault(name, set()).add(value)
        if value is None:
            self.bindings.pop(name, None)
        else:
            self.bindings[name] = value

    def _assign(self, target, value=None):
        if isinstance(target, ast.Name):
            self._bind(target.id, value, target)
        elif isinstance(target, (ast.Tuple, ast.List)):
            self._escape(target, value)
            for element in target.elts:
                self._assign(element)
        elif isinstance(target, ast.Starred):
            self._assign(target.value, value)
        else:
            self._escape(target, value)
            receiver = self.visit(target.value)
            modifies_imported_client = (
                receiver and receiver.module_paths and isinstance(target, ast.Attribute)
                and self._project_attribute(receiver, target.attr) == _PROJECT_CLIENT
            )
            if _is_boto3(receiver) or modifies_imported_client:
                self._diagnostic(target, "boto3 value modified indirectly cannot be analyzed statically")
                for name, binding in self.bindings.items():
                    if binding == receiver:
                        self._store(name, _UNSUPPORTED)
            if isinstance(target, ast.Subscript):
                self.visit(target.slice)

    def _function_scope(self, node, bindings, statements):
        names = _LocalNames()
        for statement in statements:
            names.visit(statement)
        external = names.globals | names.nonlocals
        local_names = names.locals - external
        local_names.update(argument.arg for argument in _argument_names(node.args))
        inherited = {name: value for name, value in bindings.items() if name not in local_names}
        if self.module is not None:
            for name in names.globals:
                inherited[name] = self.module.bindings.get(name)
        function = _Analyzer(self.result, inherited, module=self.module or self)
        function.external = external
        return function

    def finish(self):
        # Function bodies can see imports and clients assigned later in the enclosing
        # scope. A known value that changes after definition is ambiguous without
        # knowing when the function is invoked.
        for node, definition_bindings in self.deferred:
            bindings = self.bindings.copy()
            for name, prior in definition_bindings.items():
                if prior != bindings.get(name):
                    bindings[name] = _merge([prior, bindings.get(name)])
            function = self._function_scope(node, bindings, node.body)
            function._visit_block(node.body)
            function.finish()

    def visit_Import(self, node):
        for alias in node.names:
            name = alias.asname or alias.name.split(".")[0]
            imported = alias.name if alias.asname else name
            value = _IMPORTS.get(imported)
            if value is None:
                context = self.module or self
                context.imports.add((alias.name, 0))
                parts = tuple(alias.name.split("."))
                if parts in context.project_clients:
                    shown = parts if alias.asname else parts[:1]
                    paths = frozenset({(parts, shown)})
                    previous = self.bindings.get(name)
                    if not alias.asname and previous and previous.module_paths:
                        paths = paths | previous.module_paths
                    value = _Binding("project module", module_paths=paths)
            self._bind(name, value, node)

    def visit_ImportFrom(self, node):
        module = _IMPORTS.get(node.module) if node.level == 0 else None
        project_members = ()
        if module is None:
            context = self.module or self
            context.imports.add((node.module, node.level))
            parts = _import_parts(node.module, node.level, context.package)
            project_members = context.project_clients.get(parts, ())
        for alias in node.names:
            if alias.name == "*":
                if module is not None:
                    self._diagnostic(node, "boto3 wildcard imports cannot be analyzed statically")
                for name, binding in self.bindings.items():
                    if _is_boto3(binding):
                        self._store(name, _UNCERTAIN)
                continue
            value = _MEMBERS.get(module, {}).get(alias.name)
            if alias.name in project_members:
                value = _PROJECT_CLIENT
            elif module is None:
                # "from package import clients" can import a submodule. Record
                # it for the project pass, just as for "import package.clients".
                candidate = f"{node.module}.{alias.name}" if node.module else alias.name
                context.imports.add((candidate, node.level))
                submodule = _import_parts(candidate, node.level, context.package)
                if submodule in context.project_clients:
                    value = _Binding("project module", module_paths=frozenset({(submodule, submodule)}))
            self._bind(alias.asname or alias.name, value, node)

    def visit_Name(self, node):
        return self.bindings.get(node.id)

    def _project_attribute(self, receiver, attr):
        project_clients = (self.module or self).project_clients
        paths = set()
        for imported, shown in receiver.module_paths:
            if shown == imported:
                if attr in project_clients[imported]:
                    return _PROJECT_CLIENT
            elif imported[len(shown)] == attr:
                paths.add((imported, shown + (attr,)))
        if paths:
            return _Binding("project module", module_paths=frozenset(paths))
        return None

    def visit_Attribute(self, node):
        receiver = self.visit(node.value)
        if receiver in (_UNCERTAIN, _UNSUPPORTED):
            return receiver
        if receiver and receiver.module_paths:
            return self._project_attribute(receiver, node.attr)
        if receiver and (receiver.kind == "client" or receiver == _PROJECT_CLIENT):
            if node.attr not in {"exceptions", "meta", "waiter_names"}:
                if receiver == _PROJECT_CLIENT:
                    return _PROJECT_METHOD
                return _Binding("method", receiver.service, node.attr, receiver.api_version)
        return _MEMBERS.get(receiver, {}).get(node.attr)

    def _client(self, node):
        service_args = [keyword.value for keyword in node.keywords if keyword.arg == "service_name"]
        if node.args:
            service_args.append(node.args[0])
        if len(service_args) != 1 or not (
            isinstance(service_args[0], ast.Constant) and isinstance(service_args[0].value, str)
        ):
            self._diagnostic(node, "boto3 client service name must be a string literal")
            return _UNSUPPORTED

        api_versions = [keyword.value for keyword in node.keywords if keyword.arg == "api_version"]
        has_unpacked_positional = any(isinstance(arg, ast.Starred) for arg in node.args[:3])
        if len(node.args) >= 3 and not has_unpacked_positional:
            api_versions.append(node.args[2])

        if not api_versions and not (
            has_unpacked_positional or any(keyword.arg is None for keyword in node.keywords)
        ):
            return _Binding("client", service_args[0].value)
        if len(api_versions) == 1 and isinstance(api_versions[0], ast.Constant):
            version = api_versions[0].value
            if version is None or isinstance(version, str):
                return _Binding("client", service_args[0].value, api_version=version)
        self._diagnostic(node, "boto3 client API version must be a string literal or None")
        return _UNSUPPORTED

    def visit_Call(self, node):
        callee = self.visit(node.func)
        for argument in [*node.args, *(keyword.value for keyword in node.keywords)]:
            self._escape(argument, self.visit(argument))

        if callee == _CLIENT_FACTORY:
            return self._client(node)
        if callee == _SESSION_FACTORY:
            return _SESSION
        if callee == _RESOURCE_FACTORY:
            self._diagnostic(node, "boto3 resources are unsupported by static analysis")
            return _UNSUPPORTED
        if callee == _UNCERTAIN:
            self._diagnostic(node, "boto3 call target cannot be determined statically")
            return _UNSUPPORTED
        if callee == _PROJECT_METHOD:
            self._diagnostic(node, "boto3 client imported from a local module cannot be analyzed statically")
            return _UNSUPPORTED
        if callee and callee.kind == "method":
            if self.result is not None:
                self.result["candidates"].append({
                    "service": callee.service,
                    "method": callee.method,
                    "api_version": callee.api_version,
                    "lineno": node.lineno,
                    "col_offset": node.col_offset,
                })
        elif callee not in (None, _UNSUPPORTED):
            self._escape(node.func, callee)
        return None

    def visit_Assign(self, node):
        value = self.visit(node.value)
        for target in node.targets:
            self._assign(target, value)

    def visit_AnnAssign(self, node):
        self.visit(node.annotation)
        if node.value is not None:
            self._assign(node.target, self.visit(node.value))

    def visit_AugAssign(self, node):
        self._escape(node.target, self.visit(node.target))
        self._escape(node.value, self.visit(node.value))
        if isinstance(node.target, ast.Name):
            self._assign(node.target)

    def visit_NamedExpr(self, node):
        value = self.visit(node.value)
        self._assign(node.target, value)
        return value

    def visit_Delete(self, node):
        for target in node.targets:
            self._assign(target)

    def visit_FunctionDef(self, node):
        for expression in _function_definition_expressions(node):
            self._escape(expression, self.visit(expression))
        parent = self.class_parent or self
        self._bind(node.name, None, node)
        if self.result is not None:
            parent.deferred.append((node, parent.bindings.copy()))

    visit_AsyncFunctionDef = visit_FunctionDef

    def visit_Lambda(self, node):
        for expression in _argument_defaults(node.args):
            self._escape(expression, self.visit(expression))
        parent = self.class_parent or self
        function = self._function_scope(node, parent.bindings, [node.body])
        function._escape(node.body, function.visit(node.body))

    def visit_ClassDef(self, node):
        for expression in [*node.decorator_list, *node.bases, *(keyword.value for keyword in node.keywords)]:
            self._escape(expression, self.visit(expression))
        parent = self.class_parent or self
        module = parent.module or parent
        names = _LocalNames()
        for statement in node.body:
            names.visit(statement)
        bindings = parent.bindings.copy()
        # Class-body locals fall back to globals before they are assigned.
        for name in (names.locals | names.globals) - names.nonlocals:
            bindings[name] = module.bindings.get(name)
        class_body = _Analyzer(
            self.result, bindings, class_parent=parent, module=module,
        )
        class_body.external = names.globals | names.nonlocals
        class_body._visit_block(node.body)
        self._bind(node.name, None, node)

    def visit_Return(self, node):
        if node.value is not None:
            self._escape(node.value, self.visit(node.value))

    visit_Yield = visit_Return
    visit_YieldFrom = visit_Return

    def visit_Starred(self, node):
        return self.visit(node.value)

    def visit_Subscript(self, node):
        self._escape(node.value, self.visit(node.value))
        self._escape(node.slice, self.visit(node.slice))

    def visit_List(self, node):
        for element in node.elts:
            self._escape(element, self.visit(element))

    visit_Set = visit_List
    visit_Tuple = visit_List

    def visit_Dict(self, node):
        for entry in [*node.keys, *node.values]:
            if entry is not None:
                self._escape(entry, self.visit(entry))

    def _comprehension(self, node, *elements):
        first, *remaining = node.generators
        self._escape(first.iter, self.visit(first.iter))
        parent = self.class_parent or self
        comprehension = _Analyzer(
            self.result, parent.bindings.copy(), module=parent.module or parent,
        )
        for generator in node.generators:
            names = _LocalNames()
            names.visit(generator.target)
            for name in names.locals:
                comprehension.bindings.pop(name, None)
        comprehension._assign(first.target)
        for condition in first.ifs:
            comprehension.visit(condition)
        for generator in remaining:
            comprehension._escape(generator.iter, comprehension.visit(generator.iter))
            comprehension._assign(generator.target)
            for condition in generator.ifs:
                comprehension.visit(condition)
        for element in elements:
            comprehension._escape(element, comprehension.visit(element))

    def visit_ListComp(self, node):
        self._comprehension(node, node.elt)

    visit_SetComp = visit_ListComp
    visit_GeneratorExp = visit_ListComp

    def visit_DictComp(self, node):
        self._comprehension(node, node.key, node.value)

    def _paths(self, *blocks):
        start = self.bindings
        paths = []
        for block in blocks:
            self.bindings = start.copy()
            self._visit_block(block)
            paths.append(self.bindings)
        self.bindings = _merge_bindings(paths)

    def visit_If(self, node):
        self.visit(node.test)
        self._paths(node.body, node.orelse)

    def visit_IfExp(self, node):
        self.visit(node.test)
        start = self.bindings.copy()
        left = self.visit(node.body)
        left_bindings = self.bindings
        self.bindings = start
        right = self.visit(node.orelse)
        self.bindings = _merge_bindings([left_bindings, self.bindings])
        return _merge([left, right])

    def visit_BoolOp(self, node):
        values = []
        paths = []
        for operand in node.values:
            values.append(self.visit(operand))
            paths.append(self.bindings.copy())
        self.bindings = _merge_bindings(paths)
        return _merge(values)

    def _loop_iteration(self, node):
        if isinstance(node, ast.While):
            self.visit(node.test)
        else:
            self._assign(node.target)
        self._visit_block(node.body)

    def _loop(self, node):
        # Later iterations can see bindings from any earlier iteration.
        # Stabilize the incoming state with silent passes before reporting calls.
        head = self.bindings
        while True:
            preview = _Analyzer(None, head.copy(), self.class_parent, self.module or self)
            preview.writes = self.writes
            preview._loop_iteration(node)
            next_head = _merge_bindings([head, preview.bindings])
            if next_head == head:
                break
            head = next_head
        self.bindings = head
        if self.result is not None:
            self.bindings = head.copy()
            self._loop_iteration(node)
            self.bindings = _merge_bindings([head, self.bindings])
        self._paths([], node.orelse)

    def visit_For(self, node):
        self._escape(node.iter, self.visit(node.iter))
        self._loop(node)

    visit_AsyncFor = visit_For
    visit_While = _loop

    def visit_With(self, node):
        for item in node.items:
            self._escape(item.context_expr, self.visit(item.context_expr))
            if item.optional_vars is not None:
                self._assign(item.optional_vars)
        self._visit_block(node.body)

    visit_AsyncWith = visit_With

    def visit_Try(self, node):
        start = self.bindings.copy()
        writes = {}
        self.writes.append(writes)
        self._visit_block(node.body)
        self.writes.pop()
        # A handler can run after a write from any statement in the try body.
        exception_bindings = start.copy()
        for name, values in writes.items():
            exception_bindings[name] = _merge([start.get(name), *values])
        self._visit_block(node.orelse)
        paths = [self.bindings]
        for handler in node.handlers:
            self.bindings = exception_bindings.copy()
            if handler.type is not None:
                self.visit(handler.type)
            if handler.name:
                self._bind(handler.name, None, handler)
            self._visit_block(handler.body)
            if handler.name:
                self._bind(handler.name, None, handler)
            paths.append(self.bindings)
        self.bindings = _merge_bindings(paths)
        self._visit_block(node.finalbody)

    visit_TryStar = visit_Try

    def visit_Match(self, node):
        self._escape(node.subject, self.visit(node.subject))
        start = self.bindings
        paths = [start]
        for case in node.cases:
            self.bindings = start.copy()
            names = _LocalNames()
            names.visit(case.pattern)
            for name in names.locals:
                self._bind(name, None, case.pattern)
            if case.guard is not None:
                self.visit(case.guard)
            self._visit_block(case.body)
            paths.append(self.bindings)
        self.bindings = _merge_bindings(paths)


def analyze_file(path, project_clients=None, package=None):
    result = {"candidates": [], "diagnostics": []}
    try:
        with tokenize.open(path) as source:
            tree = ast.parse(source.read(), filename=path)
    except (OSError, SyntaxError, UnicodeError) as error:
        offset = getattr(error, "offset", None)
        result["diagnostics"].append({
            "lineno": getattr(error, "lineno", None),
            "col_offset": offset - 1 if offset else None,
            "message": "cannot read or parse Python source: " + getattr(error, "msg", str(error)),
        })
        return {**result, "imports": set(), "exports": set()}

    analyzer = _Analyzer(result)
    analyzer.project_clients = {} if project_clients is None else project_clients
    analyzer.package = package
    analyzer.visit(tree)
    analyzer.finish()
    for entries in result.values():
        entries.sort(key=lambda entry: (entry["lineno"], entry["col_offset"]))
    exports = {
        name for name, value in analyzer.bindings.items() if value and value.kind == "client"
    }
    return {**result, "imports": analyzer.imports, "exports": exports}
