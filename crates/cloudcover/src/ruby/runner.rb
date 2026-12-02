require "json"

def ruby_sources(directory)
  ignored = %w[coverage node_modules tmp vendor]
  Dir.children(directory).sort.flat_map do |entry|
    next [] if entry.start_with?(".")

    path = File.join(directory, entry)
    case File.lstat(path).ftype
    when "directory"
      ignored.include?(entry) ? [] : ruby_sources(path)
    when "file"
      entry.end_with?(".rb") ? [path] : []
    else
      []
    end
  end
end

root = ARGV.fetch(0)
calls = []
diagnostics = []
models = nil

ruby_sources(root).each do |path|
  result = analyze_source(File.binread(path))
  result.fetch(:diagnostics).each do |diagnostic|
    diagnostics << "#{path}:#{diagnostic.fetch(:line)}:#{diagnostic.fetch(:column)}: #{diagnostic.fetch(:message)}"
  end

  result.fetch(:calls).each do |call|
    client = call.fetch(:client)
    method = call.fetch(:operation)
    line = call.fetch(:line)
    column = call.fetch(:column)
    begin
      models ||= AwsSdkModels.new(root)
      mapping = models.lookup(client, method)
      calls << mapping.merge(client: client, method: method, path: path, line: line, column: column)
    rescue AwsSdkModels::Error => error
      diagnostics << "#{path}:#{line}:#{column}: #{error.message}"
    end
  end
end

puts JSON.generate(calls: calls, diagnostics: diagnostics)
