require "aws-sdk-s3"
require "aws-sdk-states"

bucket = Aws::S3::Client.new
bucket.list_objects_v2(bucket: "example")

workflow = Aws::States::Client.new
workflow.start_execution(state_machine_arn: "example")

cache = LocalCache.new
cache.delete_bucket(bucket: "example")
