import boto3 as aws
from boto3 import client as make_client


bucket = make_client("s3")
bucket.list_objects_v2(Bucket="example")

session = aws.Session()
workflow = session.client("stepfunctions")
workflow.start_execution(stateMachineArn="example")


def delete_from_local_cache(bucket):
    bucket.delete_bucket(Bucket="example")
