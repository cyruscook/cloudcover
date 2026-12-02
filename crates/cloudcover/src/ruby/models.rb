# AWS ships generated Ruby model declarations in each v3 service gem.
# Read these literals without requiring the SDK code or evaluating gemspecs.
class AwsSdkModels
  Error = Class.new(StandardError)
  Model = Struct.new(:package, :version, :service, :operations)

  CLIENT = /\AAws::([A-Z][A-Za-z0-9]*)::Client\z/
  CORE_SERVICES = %w[STS SSO SSOOIDC Signin].freeze
  METADATA = /^([ \t]*)api\.metadata = \{\r?\n(.*?)^\1\}[ \t]*\r?$/m
  SERVICE_ID = /^[ \t]*["']serviceId["'][ \t]*=>[ \t]*(["'])([^"'\r\n]+)\1[ \t]*,?[ \t]*\r?$/
  OPERATION = /^[ \t]*api\.add_operation\(:([a-z_][a-z0-9_]*), Seahorse::Model::Operation\.new\.tap do \|o\|\r?\n[ \t]*o\.name = (["'])([A-Za-z][A-Za-z0-9_]*)\2[ \t]*\r?$/

  def initialize(root)
    require "rubygems"
    require "rbconfig"

    @models = {}
    @lockfile = find_lockfile(root)
    @locked_versions = read_locked_versions(@lockfile)
    bundle_root = @lockfile ? File.dirname(@lockfile) : root
    @gem_paths = (bundle_gem_paths(bundle_root) + Gem.path).uniq
  end

  def lookup(client, method)
    namespace = client[CLIENT, 1]
    raise Error, "unsupported AWS SDK for Ruby client #{client}" unless namespace

    model = @models[namespace] ||= load_model(namespace, client)
    operation = model.operations[method]
    unless operation
      raise Error, "AWS SDK for Ruby v3 method #{client}##{method} is not a modeled API operation "\
        "in #{model.package} #{model.version}"
    end

    {package: model.package, version: model.version, service: model.service, operation: operation}
  end

  private

  def bundle_gem_paths(root)
    bundle_path = ENV["BUNDLE_PATH"]
    bundle_path = File.join("vendor", "bundle") if bundle_path.nil? || bundle_path.empty?
    [File.join(File.expand_path(bundle_path, root), "ruby", RbConfig::CONFIG.fetch("ruby_version"))]
  end

  def find_lockfile(root)
    directory = File.expand_path(root)
    loop do
      %w[Gemfile.lock gems.locked].each do |name|
        path = File.join(directory, name)
        return path if File.file?(path)
      end
      parent = File.dirname(directory)
      return nil if parent == directory

      directory = parent
    end
  end

  def read_locked_versions(lockfile)
    return {} unless lockfile

    versions = {}
    source = nil
    File.foreach(lockfile) do |line|
      source = line.strip if line.match?(/\A[A-Z]/)
      spec = line.match(/\A {4}(aws-sdk(?:-[a-z0-9-]+)?) \(([^ )]+)\)\s*\z/)
      versions[spec[1]] = [source, spec[2]] if spec
    end
    versions
  end

  def load_model(namespace, client)
    service_package = "aws-sdk-#{namespace.downcase}"
    package = CORE_SERVICES.include?(namespace) ? "aws-sdk-core" : service_package
    check_core_version
    version = locked_version(package)
    if @lockfile && !version
      raise Error, "#{package} is absent from #{@lockfile}; add the AWS SDK for Ruby v3 service gem to the bundle"
    end

    gem = installed_gem(package, service_package, version)
    unless gem
      requested = version ? "#{package} #{version}" : package
      raise Error, "AWS SDK for Ruby v3 service gem model is unavailable for #{client}; "\
        "install #{requested} and make it available through RubyGems"
    end

    gem_version, path = gem
    metadata = File.read(path, encoding: "UTF-8")
    service = metadata[METADATA, 2]&.[](SERVICE_ID, 2)
    operations = metadata.scan(OPERATION).to_h { |method, _, operation| [method, operation] }
    if !metadata.match?(/^module Aws::#{namespace}[ \t]*\r?$/) || !service || operations.empty?
      raise Error, "could not read AWS SDK for Ruby v3 model for #{client} in #{path}"
    end

    Model.new(package, gem_version.to_s, service, operations)
  rescue SystemCallError, ArgumentError => error
    raise Error, "could not read AWS SDK for Ruby v3 model for #{client}: #{error.message}"
  end

  def check_core_version
    %w[aws-sdk-core aws-sdk].each do |package|
      version = locked_version(package)
      if version && Gem::Version.new(version).segments.first != 3
        raise Error, "#{package} #{version} is outside AWS SDK for Ruby v3"
      end
    end
  end

  def locked_version(package)
    source, version = @locked_versions[package]
    return version if version.nil? || source == "GEM"

    raise Error, "AWS SDK for Ruby v3 model for #{package} is locked to unsupported #{source} source"
  end

  def installed_gem(package, service_package, locked_version)
    installed = @gem_paths.flat_map do |root|
      Dir.glob("gems/#{package}-*", base: root).filter_map do |entry|
        version = File.basename(entry).delete_prefix("#{package}-")
        next unless version.match?(/\A[0-9]+(?:\.[A-Za-z0-9]+)*\z/)
        next if locked_version && locked_version != version

        gem_version = Gem::Version.new(version)
        next if package == "aws-sdk-core" && gem_version.segments.first != 3

        path = File.join(root, entry, "lib", service_package, "client_api.rb")
        [gem_version, path] if File.file?(path)
      end
    end
    installed.max_by { |version, _| [version.prerelease? ? 0 : 1, version] }
  end
end
