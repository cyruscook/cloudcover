require "aws-sdk-s3"

Aws::S3::Client.new.list_objects_v2(bucket: "example")
