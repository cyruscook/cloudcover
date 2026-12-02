require_relative "../../src/ruby/analyze"

def assert_equal(expected, actual)
  raise "Expected #{expected.inspect}, got #{actual.inspect}" unless expected == actual
end

def operations(result)
  result.fetch(:calls).map { |call| call.values_at(:client, :operation) }
end

direct = analyze_source(<<~'RUBY')
  client = ::Aws::S3::Client.new region: "us-east-1"
  same = client
  same&.get_object bucket: "bucket", key: "key"
  result = Aws::CloudWatchLogs::Client.new.describe_log_groups
  same.public_send(:list_buckets)
  same.send("delete_object", bucket: "bucket", key: "key")
  same.__send__(:"head_bucket", bucket: "bucket")
RUBY
assert_equal([
  ["Aws::S3::Client", "get_object"],
  ["Aws::CloudWatchLogs::Client", "describe_log_groups"],
  ["Aws::S3::Client", "list_buckets"],
  ["Aws::S3::Client", "delete_object"],
  ["Aws::S3::Client", "head_bucket"]
], operations(direct))
assert_equal([3, 7], direct.fetch(:calls).first.values_at(:line, :column))
assert_equal([], direct.fetch(:diagnostics))

scopes = analyze_source(<<~'RUBY')
  ClientClass = Aws::SQS::Client
  client, secondary = ClientClass.new, Aws::SNS::Client.new
  things.each { |client; secondary| client.send_message; secondary.publish }
  things.each { client.send_message }
  def do_not_capture(client)
    client.send_message
  end
  class Other
    module Aws
      module SNS
        class Client
        end
      end
    end
    Aws::SNS::Client.new.publish
    Client = ::Aws::SNS::Client
    def self.perform
      @client = Client.new
      @client.publish
    end
  end
  client = Unrelated.new
  client.send_message
  "Aws::SNS::Client.new.publish"
  # Aws::SNS::Client.new.publish
  raise "the analyzer must never execute the input"
RUBY
assert_equal([["Aws::SQS::Client", "send_message"], ["Aws::SNS::Client", "publish"]], operations(scopes))
assert_equal([], scopes.fetch(:diagnostics))

dynamic = analyze_source(<<~'RUBY')
  client = Aws::S3::Client.new
  client.public_send(operation)
  client.method(:get_object).call
  client = choose_s3 ? client : Aws::SQS::Client.new
  client.list_buckets
  Aws::S3::Resource.new.bucket("sample")
  def make_client
    Aws::SQS::Client.new
  end
  receiver.work(client: Aws::S3::Client.new)
  class Store
    def read
      @client.get_object
    end
    def initialize
      @client = Aws::S3::Client.new
    end
  end
RUBY
assert_equal([], dynamic.fetch(:calls))
assert_equal([2, 3, 5, 6, 7, 10, 13], dynamic.fetch(:diagnostics).map { |diagnostic| diagnostic.fetch(:line) })
assert_equal(true, dynamic.fetch(:diagnostics).last.fetch(:message).include?("@client across scopes"))

flow = analyze_source(<<~'RUBY')
  client = Aws::S3::Client.new
  while flag
    client.get_object
    client = Aws::DynamoDB::Client.new
  end

  client = Aws::S3::Client.new
  [1, 2].each do
    client.get_object
    client = Aws::DynamoDB::Client.new
  end

  client = Aws::S3::Client.new
  begin
    if flag
      client = Aws::DynamoDB::Client.new
      raise "error"
      client = Aws::S3::Client.new
    end
  rescue
    client.get_object
  end

  client = Aws::S3::Client.new
  while flag
    if flag
      client = Aws::DynamoDB::Client.new
      break
    end
    client = Aws::S3::Client.new
  end
  client.get_object
RUBY
assert_equal([], flow.fetch(:calls))
assert_equal([3, 9, 21, 32], flow.fetch(:diagnostics).map { |diagnostic| diagnostic.fetch(:line) })

other_syntax = analyze_source(<<~'RUBY')
  case input
  in {**nil}
    true
  end
  *, other = input
  Aws::S3::Client.new.list_buckets
RUBY
assert_equal([["Aws::S3::Client", "list_buckets"]], operations(other_syntax))
assert_equal([], other_syntax.fetch(:diagnostics))

invalid = analyze_source(%(Aws::S3::Client.new.list_buckets\n"unterminated\n))
assert_equal([], invalid.fetch(:calls))
assert_equal(2, invalid.fetch(:diagnostics).first.fetch(:line))
