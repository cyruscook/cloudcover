require "ripper"

# Inspect syntax only. The Ruby files being analyzed never enter Ruby's load path.
class CloudCoverRubySource
  class Parser < Ripper::SexpBuilderPP
    attr_reader :diagnostics

    def initialize(source)
      super(source)
      @diagnostics = []
    end

    def on_parse_error(message)
      @diagnostics << {message: message, line: lineno, column: column + 1}
    end

    alias compile_error on_parse_error
  end

  # A value can have multiple possible types after branches or closures. Nil
  # stands for a value whose type this analysis cannot determine.
  Value = Struct.new(:kind, :name)
  UNKNOWN = [nil].freeze
  MAX_LOOP_PASSES = 16
  CLIENT_NAMESPACE = /\AAws::[A-Z][A-Za-z0-9]*::Client\z/
  RESOURCE_NAMESPACE = /\AAws::[A-Z][A-Za-z0-9]*::Resource\z/
  SERVICE_NAMESPACE = /\AAws::[A-Z][A-Za-z0-9]*\z/
  DIRECT_DISPATCH = %w[send public_send __send__].freeze
  REFLECTIVE_DISPATCH = %w[method public_method singleton_method instance_eval instance_exec].freeze

  def analyze(source)
    parser = Parser.new(source)
    tree = parser.parse
    @calls = []
    @diagnostics = parser.diagnostics
    @object_scope = [:main]
    @assignment_history = []
    @shared_client_bindings = {}
    @unresolved_shared_receivers = []
    if @diagnostics.empty?
      if tree
        visit(tree, {}, [])
      else
        @diagnostics << {message: "could not parse Ruby source", line: 1, column: 1}
      end
    end
    @unresolved_shared_receivers.each do |key, method|
      if @shared_client_bindings.key?(key)
        diagnostic("cannot resolve AWS SDK for Ruby client stored in #{key.last} across scopes", method)
      end
    end
    unresolved = @diagnostics.to_h { |diagnostic| [diagnostic.values_at(:line, :column), true] }
    calls = @calls.reject { |call| unresolved.key?(call.values_at(:line, :column)) }
    {calls: calls.uniq.sort_by { |call| [call[:line], call[:column]] },
     diagnostics: @diagnostics.uniq.sort_by { |diagnostic| [diagnostic[:line], diagnostic[:column]] }}
  end

  private

  def visit(node, bindings, nesting)
    return UNKNOWN unless node.is_a?(Array)
    return visit_all(node, bindings, nesting) unless node.first.is_a?(Symbol)

    case node[0]
    when :program, :paren, :else, :begin, :ensure
      visit(node[1], bindings, nesting)
    when :var_ref, :const_ref, :top_const_ref, :const_path_ref
      reference(node, bindings, nesting)
    when :assign
      value = visit(node[2], bindings, nesting)
      assign(node[1], value, bindings, nesting)
      value
    when :opassign
      operator_assignment(node, bindings, nesting)
    when :massign
      multiple_assignment(node[1], node[2], bindings, nesting)
    when :array, :hash
      if aws_client?(visit_arguments(node[1], bindings, nesting))
        diagnostic("cannot track AWS SDK for Ruby client stored in a collection", first_token(node))
      end
      UNKNOWN
    when :call, :command_call
      call(node, node[4], bindings, nesting)
    when :command
      check_client_arguments(visit_arguments(node[2], bindings, nesting), node[1])
    when :method_add_arg
      call(node[1], node[2], bindings, nesting)
    when :return, :yield, :super
      check_client_arguments(visit_arguments(node[1], bindings, nesting), first_token(node), node[0].to_s)
    when :method_add_block
      value = visit(node[1], bindings, nesting)
      visit_block(node[2], bindings, nesting)
      value
    when :lambda
      child = bindings.dup
      with_object_scope(@object_scope) do
        with_assignment_history([]) do
          visit_params(node[1], child, nesting)
          visit(node[2], child, nesting)
        end
      end
      UNKNOWN
    when :def, :defs
      visit_method(node, bindings, nesting)
    when :class, :module
      visit_namespace(node, bindings, nesting)
    when :sclass
      visit(node[1], bindings, nesting)
      scope = self_reference?(node[1]) ? [nesting.first, :singleton_class] : [node[1].object_id]
      with_object_scope(scope) do
        with_assignment_history([]) { visit(node[2], constant_bindings(bindings), nesting) }
      end
      UNKNOWN
    when :if, :unless, :elsif, :ifop, :if_mod, :unless_mod
      visit(node[1], bindings, nesting)
      alternatives(bindings, nesting, node[2], node[3])
    when :binary
      left = visit(node[1], bindings, nesting)
      if [:"&&", :"||", :and, :or].include?(node[2])
        child = bindings.dup
        value = left | visit(node[3], child, nesting)
        merge_bindings(bindings, child)
        value
      else
        visit(node[3], bindings, nesting)
        UNKNOWN
      end
    when :case
      visit(node[1], bindings, nesting)
      visit(node[2], bindings, nesting)
    when :when
      visit(node[1], bindings, nesting)
      alternatives(bindings, nesting, node[2], node[3])
    when :in
      matched = bindings.dup
      invalidate_targets(node[1], matched, nesting)
      visit(node[1], matched, nesting)
      value = visit(node[2], matched, nesting) | visit(node[3], bindings, nesting)
      merge_bindings(bindings, matched)
      value
    when :bodystmt
      visit_body(node, bindings, nesting)
    when :rescue_mod
      visit_protected_body(node[1], node[2], nil, bindings, nesting)
    when :rescue
      visit(node[1], bindings, nesting)
      handled = bindings.dup
      assign(node[2], UNKNOWN, handled, nesting)
      value = visit(node[3], handled, nesting) | visit(node[4], bindings, nesting)
      merge_bindings(bindings, handled)
      value
    when :break, :next, :redo
      check_client_arguments(visit_arguments(node[1], bindings, nesting), first_token(node), node[0].to_s)
      @loop_transfers&.push(bindings.dup)
      UNKNOWN
    when :while, :until, :while_mod, :until_mod
      repeated(node, bindings) do |iteration|
        condition, body = node[1..2]
        if [:while_mod, :until_mod].include?(node[0]) && body[0] == :begin
          visit(body, iteration, nesting)
          visit(condition, iteration, nesting)
        else
          visit(condition, iteration, nesting)
          visit(body, iteration, nesting)
        end
      end
      UNKNOWN
    when :for
      visit(node[2], bindings, nesting)
      repeated(node, bindings) do |iteration|
        invalidate_targets(node[1], iteration, nesting)
        visit(node[3], iteration, nesting)
      end
      UNKNOWN
    else
      visit_all(node.drop(1), bindings, nesting)
      UNKNOWN
    end
  end

  def visit_all(nodes, bindings, nesting)
    nodes.reduce(UNKNOWN) { |_, node| visit(node, bindings, nesting) }
  end

  def default_binding(key)
    return UNKNOWN unless key.is_a?(Array)

    name = key[1]
    kind = case name
           when CLIENT_NAMESPACE then :constructor
           when RESOURCE_NAMESPACE then :resource
           when SERVICE_NAMESPACE, "Aws" then :aws_namespace
           else :namespace
           end
    [Value.new(kind, name)]
  end

  def lookup(bindings, key)
    bindings.fetch(key) { default_binding(key) }
  end

  def reference(node, bindings, nesting)
    case node[0]
    when :const_path_ref
      visit(node[1], bindings, nesting).flat_map do |namespace|
        if namespace && [:namespace, :aws_namespace].include?(namespace.kind)
          lookup(bindings, [:constant, "#{namespace.name}::#{node[2][1]}"])
        else
          UNKNOWN
        end
      end.uniq
    when :top_const_ref
      lookup(bindings, [:constant, node[1][1]])
    else
      token = node[1]
      if token[0] == :@const
        name = token[1]
        key = nesting.map { |parent| [:constant, "#{parent}::#{name}"] }
                     .find { |candidate| bindings.key?(candidate) }
        lookup(bindings, key || [:constant, name])
      else
        lookup(bindings, token[1])
      end
    end
  end

  def constant_target(node, nesting)
    case node[0]
    when :top_const_ref, :top_const_field
      node[1][1]
    when :const_path_ref, :const_path_field
      owner = constant_target(node[1], nesting)
      "#{owner}::#{node[2][1]}" if owner
    when :const_ref, :var_ref, :var_field
      [nesting.first, node[1][1]].compact.join("::") if node[1]&.first == :@const
    end
  end

  def target_key(target, nesting)
    return unless target

    if target[0] == :var_field && target[1] && target[1][0] != :@const
      target[1][1]
    elsif (name = constant_target(target, nesting))
      [:constant, name]
    end
  end

  def assign(target, value, bindings, nesting)
    key = target_key(target, nesting)
    if key
      bindings[key] = value
      record_assignment(key, value)
      if (shared = shared_binding_key(key)) && aws_client?(value)
        @shared_client_bindings[shared] = true
      end
    else
      visit(target, bindings, nesting)
      if aws_client?(value)
        diagnostic("cannot track AWS SDK for Ruby client assigned through a property or index", first_token(target))
      end
    end
  end

  def invalidate_targets(node, bindings, nesting)
    return unless node.is_a?(Array)

    if node.first == :var_field
      assign(node, UNKNOWN, bindings, nesting)
    else
      node.each { |child| invalidate_targets(child, bindings, nesting) }
    end
  end

  def multiple_assignment(targets, source, bindings, nesting)
    expressions = case source[0]
                  when :array then source[1]
                  when :mrhs_new_from_args then source[1] + source.drop(2)
                  end
    if expressions.is_a?(Array) && !expressions.first.is_a?(Symbol) &&
       !targets.first.is_a?(Symbol) && targets.all? { |target| target[0] == :var_field }
      values = expressions.map { |expression| visit(expression, bindings, nesting) }
      targets.each_with_index { |target, index| assign(target, values.fetch(index, UNKNOWN), bindings, nesting) }
    else
      visit(source, bindings, nesting)
      visit(targets, bindings, nesting)
      invalidate_targets(targets, bindings, nesting)
    end
    UNKNOWN
  end

  def operator_assignment(node, bindings, nesting)
    target, operator, source = node.drop(1)
    key = target_key(target, nesting)
    previous = lookup(bindings, key)
    truthy = previous.all? { |value| value && value.kind != :namespace }
    if operator[1] == "||=" && truthy
      value = previous
    elsif (operator[1] == "&&=" && truthy) ||
          (operator[1] == "||=" && key.is_a?(String) && !bindings.key?(key))
      value = visit(source, bindings, nesting)
    elsif ["||=", "&&="].include?(operator[1])
      child = bindings.dup
      value = previous | visit(source, child, nesting)
      merge_bindings(bindings, child)
    else
      visit(source, bindings, nesting)
      value = UNKNOWN
    end
    assign(target, value, bindings, nesting)
    value
  end

  def alternatives(bindings, nesting, left, right)
    child = bindings.dup
    value = visit(left, child, nesting) | visit(right, bindings, nesting)
    merge_bindings(bindings, child)
    value
  end

  def merge_bindings(bindings, other)
    (bindings.keys | other.keys).each do |key|
      bindings[key] = lookup(bindings, key) | lookup(other, key)
    end
  end

  def repeated(node, bindings)
    previous_transfers = @loop_transfers
    MAX_LOOP_PASSES.times do
      initial = bindings.dup
      iteration = initial.dup
      @loop_transfers = []
      yield iteration
      @loop_transfers.each { |transfer| merge_bindings(iteration, transfer) }
      merge_bindings(bindings, iteration)
      return if bindings == initial
    end
    if bindings.values.any? { |values| aws_client?(values) }
      diagnostic("cannot determine AWS SDK for Ruby client across repeated execution", first_token(node))
    end
  ensure
    @loop_transfers = previous_transfers
  end

  def record_assignment(key, value)
    @assignment_history.each do |history|
      history[key] = history.fetch(key, []) | value
    end
  end

  def with_assignment_history(history)
    previous = @assignment_history
    @assignment_history = history
    yield
  ensure
    @assignment_history = previous
  end

  def visit_body(node, bindings, nesting)
    body, rescue_clause, else_clause, ensure_clause = node.drop(1)
    value = if rescue_clause
              visit_protected_body(body, rescue_clause, else_clause, bindings, nesting)
            else
              visit(body, bindings, nesting)
            end
    visit(ensure_clause, bindings, nesting)
    value
  end

  def visit_protected_body(body, rescue_clause, else_clause, bindings, nesting)
    # An exception can occur between any pair of assignments in the body.
    rescue_bindings = bindings.dup
    value = with_assignment_history([*@assignment_history, rescue_bindings]) do
      visit(body, bindings, nesting)
    end
    merge_bindings(rescue_bindings, bindings)
    value = visit(else_clause, bindings, nesting) if else_clause
    value |= visit(rescue_clause, rescue_bindings, nesting)
    merge_bindings(bindings, rescue_bindings)
    value
  end

  def constant_bindings(bindings)
    bindings.select { |key, _| key.is_a?(Array) }
  end

  def self_reference?(node)
    node[0] == :var_ref && node[1][0, 2] == [:@kw, "self"]
  end

  def with_object_scope(scope)
    previous = @object_scope
    previous_transfers = @loop_transfers
    @object_scope = scope
    @loop_transfers = nil
    yield
  ensure
    @object_scope = previous
    @loop_transfers = previous_transfers
  end

  def visit_method(node, bindings, nesting)
    scope = if node[0] == :defs
              visit(node[1], bindings, nesting)
              self_reference?(node[1]) ? @object_scope : [node[1].object_id]
            elsif @object_scope.last == :singleton_class
              [nesting.first, :class]
            else
              [nesting.first, :instance]
            end
    params, body = node.last(2)
    child = constant_bindings(bindings)
    value = with_object_scope(scope) do
      with_assignment_history([]) do
        visit_params(params, child, nesting)
        visit(body, child, nesting)
      end
    end
    name = node[-3]
    if name[1] != "initialize" && aws_client?(value)
      diagnostic("cannot track AWS SDK for Ruby client returned from #{name[1]}", name)
    end
    UNKNOWN
  end

  def visit_namespace(node, bindings, nesting)
    visit(node[2], bindings, nesting) if node[0] == :class
    name = constant_target(node[1], nesting)
    child = constant_bindings(bindings)
    if name
      # A declaration can shadow an SDK constant (including the top-level Aws).
      child[[:constant, name]] = name.start_with?("Aws::") || name == "Aws" ? UNKNOWN : [Value.new(:namespace, name)]
      nesting = [name, *nesting]
    end
    with_object_scope([name, :class]) do
      with_assignment_history([]) { visit(node.last, child, nesting) }
    end
    bindings.merge!(constant_bindings(child))
    UNKNOWN
  end

  def visit_block(node, bindings, nesting)
    repeated(node, bindings) { |child| visit_block_pass(node, bindings, child, nesting) }
  end

  def visit_block_pass(node, bindings, child, nesting)
    block_vars = node[1]
    # A nested rescue can track all block variables. The enclosing rescue only
    # sees writes to captured variables after accounting for local shadowing.
    captured = {}
    shadowed = with_assignment_history([captured]) do
      names = if block_vars
                locals = parameter_names(block_vars[2])
                locals.each { |name| child[name] = UNKNOWN }
                visit_params(block_vars[1], child, nesting) | locals
              else
                []
              end
      visit(node[2], child, nesting)
      names
    end
    # Only previously declared locals, surrounding object variables and constants
    # can be written through a block. Parameters and explicit block locals shadow them.
    writable = ->(key) do
      !shadowed.include?(key) && (bindings.key?(key) || key.is_a?(Array) || key.start_with?("@", "$"))
    end
    [child, *@loop_transfers].each do |state|
      state.select! { |key, _| writable.call(key) }
      state.replace(bindings.merge(state))
    end
    captured.each { |key, value| record_assignment(key, value) if writable.call(key) }
  end

  def visit_params(node, bindings, nesting)
    node = node[1] if node&.first == :paren
    return [] unless node&.first == :params

    required, optional, rest, post, keywords, keyword_rest, block = node.drop(1)
    names = parameter_names([required, rest, post, keyword_rest, block])
    names.each { |name| bindings[name] = UNKNOWN }
    (Array(optional) + Array(keywords)).each do |token, default|
      name = token[1].delete_suffix(":")
      names << name
      bindings[name] = visit(default, bindings, nesting) | UNKNOWN
    end
    names
  end

  def parameter_names(node)
    return [] unless node.is_a?(Array)
    return [node[1]] if node.first == :@ident

    node.flat_map { |item| parameter_names(item) }
  end

  def call(node, arguments, bindings, nesting)
    unless [:call, :command_call].include?(node[0])
      visit(node, bindings, nesting)
      return check_client_arguments(visit_arguments(arguments, bindings, nesting), first_token(node))
    end

    receivers = visit(node[1], bindings, nesting)
    passed = visit_arguments(arguments, bindings, nesting)
    token = node[3]
    return check_client_arguments(passed, first_token(node[1])) unless token.is_a?(Array)

    check_client_arguments(passed, token)

    if receivers == UNKNOWN && node[1][0] == :var_ref
      key = node[1][1][1]
      shared = shared_binding_key(key)
      @unresolved_shared_receivers << [shared, token] if shared && !bindings.key?(key)
    end

    name = token[1]
    if name == "new" && receivers.any? { |receiver| receiver && [:constructor, :resource].include?(receiver.kind) }
      if receivers.any? { |receiver| receiver&.kind == :resource }
        diagnostic("AWS SDK for Ruby resource objects are unsupported. Use a low-level client.", token)
      end
      return receivers.map { |receiver| Value.new(:client, receiver.name) if receiver&.kind == :constructor }.uniq
    end

    clients = receivers.select { |receiver| receiver&.kind == :client }
    if clients.empty?
      dynamic = DIRECT_DISPATCH.include?(name) || REFLECTIVE_DISPATCH.include?(name)
      if (dynamic || name == "const_get") && receivers.any? { |receiver| receiver&.kind == :aws_namespace }
        diagnostic("cannot resolve dynamic AWS SDK constant lookup", token)
      elsif (dynamic || name == "allocate") && receivers.any? { |receiver| receiver && [:constructor, :resource].include?(receiver.kind) }
        diagnostic("cannot resolve reflective construction of an AWS SDK for Ruby client", token)
      end
      return UNKNOWN
    end
    if receivers.length != 1
      diagnostic("cannot determine a single AWS SDK for Ruby client for #{name}", token)
      return UNKNOWN
    end

    client = clients.first.name
    if DIRECT_DISPATCH.include?(name)
      operation = dispatch_literal(arguments)
      if operation
        record_call(client, operation, token)
      else
        diagnostic("cannot resolve dynamic dispatch on #{client} through #{name}", token)
      end
    elsif REFLECTIVE_DISPATCH.include?(name)
      diagnostic("cannot resolve reflective dispatch on #{client} through #{name}", token)
    else
      record_call(client, name, token)
    end
    UNKNOWN
  end

  def shared_binding_key(key)
    return unless key.is_a?(String)

    if key.start_with?("$")
      [:global, key]
    elsif key.start_with?("@@")
      [@object_scope.first, :class_variable, key]
    elsif key.start_with?("@")
      [*@object_scope, key]
    end
  end

  def aws_client?(values)
    values.any? { |value| value && [:constructor, :client].include?(value.kind) }
  end

  def check_client_arguments(values, token, name = token&.[](1))
    if token && aws_client?(values)
      diagnostic("cannot track AWS SDK for Ruby client passed through #{name}", token)
    end
    UNKNOWN
  end

  def visit_arguments(node, bindings, nesting)
    return UNKNOWN unless node.is_a?(Array)

    case node[0]
    when :arg_paren
      visit_arguments(node[1], bindings, nesting)
    when :args_add_block, :args_add_star
      node.drop(1).flat_map { |part| visit_arguments(part, bindings, nesting) }
    when :bare_assoc_hash, :hash, :assoclist_from_args, :array
      visit_arguments(node[1], bindings, nesting)
    when :assoc_new, :assoc_splat
      node.drop(1).flat_map { |part| visit_arguments(part, bindings, nesting) }
    else
      if node.first.is_a?(Symbol)
        visit(node, bindings, nesting)
      else
        node.flat_map { |part| visit_arguments(part, bindings, nesting) }
      end
    end
  end

  def first_token(node)
    return unless node.is_a?(Array)
    return node if node.first.is_a?(Symbol) && node.first.to_s.start_with?("@")

    node.each do |part|
      token = first_token(part)
      return token if token
    end
    nil
  end

  def dispatch_literal(arguments)
    arguments = arguments[1] while [:arg_paren, :args_add_block, :args_add_star].include?(arguments&.first)
    literal = arguments&.first
    return unless literal.is_a?(Array)

    name = case literal[0]
           when :symbol_literal
             literal[1][1][1]
           when :string_literal, :dyna_symbol
             content = literal[1].drop(1)
             content.map { |part| part[1] }.join if content.all? { |part| part.first == :@tstring_content }
           end
    name if name&.match?(/\A[a-zA-Z_][a-zA-Z_0-9]*[!?=]?\z/)
  end

  def record_call(client, operation, token)
    line, column = token[2]
    @calls << {client: client, operation: operation, line: line, column: column + 1}
  end

  def diagnostic(message, token)
    return unless token

    line, column = token[2]
    @diagnostics << {message: message, line: line, column: column + 1}
  end
end

def analyze_source(source)
  CloudCoverRubySource.new.analyze(source)
end
