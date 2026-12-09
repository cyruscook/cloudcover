package main

import (
	"bytes"
	"strings"
	"testing"
)

func TestMappingOutputRefusesWholeRestoreSnapshot(t *testing.T) {
	ordinary := mappingRow{Kind: "resource", TypeName: "aws_s3_bucket", Action: "read", APIMethods: []apiMethod{{Service: "s3", Name: "GetBucketLocation"}}}
	for _, service := range []string{"timestream-influxdb", "TimestreamInfluxDB", "unrecognized"} {
		for _, name := range []string{"RestoreFromDbBackup", "restorefromdbbackup"} {
			for _, action := range []string{"create", "update", "future_action"} {
				var output bytes.Buffer
				held := mappingRow{Kind: "resource", TypeName: "aws_example", Action: action, APIMethods: []apiMethod{{Service: service, Name: name}}}
				err := encodeMappingRows(&output, []mappingRow{ordinary, held})
				if err == nil || !strings.Contains(err.Error(), "refusing the complete snapshot") || output.Len() != 0 {
					t.Fatalf("partial/unsafe output: %q, %v", output.String(), err)
				}
			}
		}
	}
	var output bytes.Buffer
	if err := encodeMappingRows(&output, []mappingRow{ordinary}); err != nil {
		t.Fatal(err)
	}
	const expected = "[{\"kind\":\"resource\",\"type_name\":\"aws_s3_bucket\",\"action\":\"read\",\"api_methods\":[{\"service\":\"s3\",\"name\":\"GetBucketLocation\"}]}]\n"
	if output.String() != expected {
		t.Fatalf("ordinary output changed: %s", output.String())
	}
}
