# This runner follows analyzer.py in the embedded script.
import json
import os
from importlib.machinery import PathFinder
from importlib.metadata import PackageNotFoundError, version


MODEL_TYPE = "service-2"
IGNORED_DIRECTORIES = {
    "__pycache__",
    "__pypackages__",
    "build",
    "dist",
    "node_modules",
    "site-packages",
    "venv",
}


def _raise_scan_error(error):
    raise error


def _source_paths(root):
    for directory, subdirs, names in os.walk(root, onerror=_raise_scan_error):
        subdirs[:] = sorted(
            name
            for name in subdirs
            if not name.startswith(".")
            and name not in IGNORED_DIRECTORIES
            and not os.path.isfile(os.path.join(directory, name, "pyvenv.cfg"))
        )
        for name in sorted(names):
            if name.endswith(".py"):
                path = os.path.join(directory, name)
                if not os.path.islink(path) and os.path.isfile(path):
                    yield path


def _local_boto3(root, path):
    directory = os.path.dirname(os.path.abspath(path))
    import_paths = [directory]
    while directory != root:
        directory = os.path.dirname(directory)
        import_paths.append(directory)
    # Inspect the import spec without loading the module. A namespace directory
    # alone cannot shadow the installed regular boto3 package.
    spec = PathFinder.find_spec("boto3", import_paths)
    return spec.origin if spec is not None else None


class _SdkModels:
    def __init__(self):
        try:
            self.version = version("boto3")
            from botocore import xform_name
            from botocore.loaders import Loader
        except (PackageNotFoundError, ImportError) as error:
            raise RuntimeError(
                "boto3 and botocore are required to resolve Python AWS SDK calls. "
                "Install boto3 in the project Python environment and select its "
                "interpreter with CLOUDCOVER_PYTHON."
            ) from error

        # Exclude user model overrides, including ~/.aws/models and AWS_DATA_PATH.
        self.loader = Loader(
            extra_search_paths=[Loader.BUILTIN_DATA_PATH],
            include_default_search_paths=False,
        )
        self.services = set(self.loader.list_available_services(MODEL_TYPE))
        if not self.services:
            raise RuntimeError("the installed botocore package contains no AWS service models")
        self.xform_name = xform_name
        self.operations = {}

    def resolve(self, service, api_version, method):
        if service not in self.services:
            return None, f"service {service!r} is absent from the installed botocore models"
        if api_version is not None and api_version not in self.loader.list_api_versions(
            service, MODEL_TYPE
        ):
            return None, f"API version {api_version!r} is absent from the botocore model for {service!r}"

        key = service, api_version
        if key not in self.operations:
            model = self.loader.load_service_model(service, MODEL_TYPE, api_version)
            # Use the SDK's method-name transformation, including its acronym handling.
            methods = {self.xform_name(name): name for name in model["operations"]}
            self.operations[key] = model["metadata"]["serviceId"], methods

        service_id, methods = self.operations[key]
        if method not in methods:
            return None, f"method {method!r} is absent from the installed botocore model for {service!r}"
        return {"service": service_id, "name": methods[method]}, None


def _source_location(path, item):
    column = item["col_offset"]
    return {
        "path": path,
        "line": item["lineno"],
        "column": column + 1 if column is not None else None,
    }


def _module_name(root, path):
    directory, filename = os.path.split(os.path.relpath(path, root))
    package = tuple(directory.split(os.sep)) if directory else ()
    module = package if filename == "__init__.py" else (*package, filename[:-3])
    if all(part.isidentifier() for part in module):
        return module, package
    return None, None


def _analyze_sources(root):
    root_absolute = os.path.abspath(root)
    root_is_package = os.path.isfile(os.path.join(root, "__init__.py"))
    sources = []
    modules = {}
    for path in _source_paths(root):
        result = analyze_file(path)
        shadow = None
        if result["candidates"] or result["exports"]:
            shadow = _local_boto3(root_absolute, path)
        module, package = _module_name(root, path)
        if module is not None:
            if module in modules or shadow is not None:
                modules[module] = None
            else:
                modules[module] = result["exports"]
        package_context = (package, root_is_package) if package is not None else None
        sources.append((path, package_context, result, shadow))

    project_clients = {name: members for name, members in modules.items() if members}
    for path, package, result, shadow in sources:
        if any(
            _import_parts(name, level, package) in project_clients
            for name, level in result["imports"]
        ):
            result = analyze_file(path, project_clients, package)
        yield path, result, shadow


def _analyze_directory(root):
    calls = []
    diagnostics = []
    models = None
    for path, result, shadow in _analyze_sources(root):
        diagnostics.extend(
            {**_source_location(path, diagnostic), "message": diagnostic["message"]}
            for diagnostic in result["diagnostics"]
        )
        candidates = result["candidates"]
        if candidates and shadow is not None:
            diagnostics.append(
                {
                    **_source_location(path, candidates[0]),
                    "message": f"local module {shadow!r} can shadow the installed boto3 SDK",
                }
            )
            continue
        for item in candidates:
            service = item["service"]
            method = item["method"]
            location = _source_location(path, item)
            if service is None:
                diagnostics.append({**location, "message": "boto3 client service is not static"})
                continue
            if models is None:
                models = _SdkModels()
            candidate, diagnostic = models.resolve(service, item.get("api_version"), method)
            if diagnostic is not None:
                diagnostics.append({**location, "message": diagnostic})
                continue
            calls.append(
                {
                    **location,
                    "reference": {"module": "boto3", "receiver": service, "name": method},
                    "candidate": candidate,
                }
            )
    return {"calls": calls, "diagnostics": diagnostics, "sdk_version": models.version if models else None}


if __name__ == "__main__":
    import sys

    try:
        response = _analyze_directory(sys.argv[1])
    except (OSError, RuntimeError) as error:
        response = {"error": str(error)}
    print(json.dumps(response))
