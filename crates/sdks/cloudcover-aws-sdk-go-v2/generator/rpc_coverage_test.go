package main

import (
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

func TestExecutableRPCCompletenessBothAnalyzers(t *testing.T) {
	binary := filepath.Join(t.TempDir(), "analyzer")
	if output, err := exec.Command("go", "build", "-buildvcs=false", "-o", binary, ".").CombinedOutput(); err != nil {
		t.Fatalf("build: %v: %s", err, output)
	}
	dir := t.TempDir()
	write := func(name, source string) {
		t.Helper()
		if err := os.WriteFile(filepath.Join(dir, name), []byte(source), 0600); err != nil {
			t.Fatal(err)
		}
	}
	const module = "example.com/fixture"
	write("go.mod", "module "+module+"\n\ngo 1.24.0\n")
	write("client.go", `package example
 type Client struct{}
 func (*Client) Options() {}
 func (*Client) invokeOperation(ctx any, name string, input any) {}
 func (*Client) invokeEventStreamOperation(ctx any, name string, input any) {}
 func (*Client) invokeFutureStream(ctx any, name string, input any) {}
 func signing() { signingName := "example"; _ = signingName }
 `)
	write("api_op_Ordinary.go", `package example
 func (c *Client) Ordinary(){c.invokeOperation(nil,"OrdinaryWire",nil)}
 func (*Client) Helper(){}
 type Output struct{}
 func (*Output) GetStream(){}
 `)
	for _, dispatcher := range []string{"invokeFutureStream", "invokeEventStreamOperation"} {
		write("api_op_Stream.go", "package example\nfunc(c *Client) Stream(){c."+dispatcher+"(nil,\"StreamWire\",nil)}")
		for _, fast := range []bool{false, true} {
			args := []string{"--service-dir", dir, "--module-path", module}
			if fast {
				args = append(args, "--fast")
			}
			cmd := exec.Command(binary, args...)
			var stderr strings.Builder
			cmd.Stderr = &stderr
			output, err := cmd.Output()
			if dispatcher == "invokeFutureStream" {
				if err == nil || len(output) != 0 || !strings.Contains(stderr.String(), "Client.Stream has no analyzed API mapping") {
					t.Fatalf("fast=%v err=%v stdout=%s stderr=%s", fast, err, output, stderr.String())
				}
			} else if err != nil || !strings.Contains(string(output), "StreamWire") || !strings.Contains(string(output), "OrdinaryWire") {
				t.Fatalf("fast=%v err=%v stdout=%s stderr=%s", fast, err, output, stderr.String())
			}
		}
	}
}
