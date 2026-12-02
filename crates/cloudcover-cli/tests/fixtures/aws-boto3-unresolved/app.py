import boto3


bucket = boto3.client("s3")
bucket.list_objects_v2(Bucket="example")
bucket.rename_object(Bucket="example", Key="destination", RenameSource="source")
