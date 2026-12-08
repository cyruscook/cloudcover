package main

import (
	"go/types"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"testing"

	"golang.org/x/tools/go/ssa"
)

// Executable controlled fixture of the reviewed native framework dispatch. The
// mock client only records calls. Receipt checks below separately bind upstream.
func TestNativeFrameworkTagDispatch(t *testing.T) {
	dir := t.TempDir()
	const sdk = "github.com/aws/aws-sdk-go/service/fixture"
	files := map[string]string{
		"go.mod":     "module " + providerModulePath + "\n\ngo 1.27.0\nrequire " + sdk + " v1.0.0\nreplace " + sdk + " => ./sdk\n",
		"sdk/go.mod": "module " + sdk + "\n\ngo 1.27.0\n",
		"sdk/client.go": `package fixture
type Client struct { Calls []string }
func(c *Client) DescribeEventBus(){c.Calls=append(c.Calls,"DescribeEventBus")}
func(c *Client) ListTagsForResource(){c.Calls=append(c.Calls,"ListTagsForResource")}
func(c *Client) TagResource(){c.Calls=append(c.Calls,"TagResource")}
func(c *Client) UntagResource(){c.Calls=append(c.Calls,"UntagResource")}
`,
		"internal/provider/provider.go": "package provider\n",
		"internal/service/eventbridgev2/resource.go": `package eventbridgev2
import sdk "` + sdk + `"
type servicePackage struct{}
func(*servicePackage) ListTags(c *sdk.Client){c.ListTagsForResource()}
func(*servicePackage) UpdateTags(c *sdk.Client, added, removed bool){if removed{c.UntagResource()};if added{c.TagResource()}}
func Read(c *sdk.Client){c.DescribeEventBus()}
// A tags-only resource's inner Update is intentionally a no-op.
func Update(c *sdk.Client){}
func WrappedRead(c *sdk.Client, success, nonnull, tagsPresent bool){Read(c);if success&&nonnull&&!tagsPresent{new(servicePackage).ListTags(c)}}
func WrappedUpdate(c *sdk.Client, changed, added, removed bool){if changed{new(servicePackage).UpdateTags(c,added,removed)};Update(c)}
`,
		"internal/service/eventbridgev2/resource_test.go": `package eventbridgev2
import("testing";"slices"; sdk "` + sdk + `")
func TestCalls(t *testing.T){
 for _,tc:=range []struct{success,nonnull,present bool;want []string}{
 {true,true,false,[]string{"DescribeEventBus","ListTagsForResource"}},
 {false,true,false,[]string{"DescribeEventBus"}},
 {true,false,false,[]string{"DescribeEventBus"}},
 {true,true,true,[]string{"DescribeEventBus"}},
 }{c:=&sdk.Client{};WrappedRead(c,tc.success,tc.nonnull,tc.present);if !slices.Equal(c.Calls,tc.want){t.Fatal(c.Calls,tc.want)}}
 for _,tc:=range []struct{changed,added,removed bool;want []string}{
 {false,true,true,nil},{true,true,false,[]string{"TagResource"}},
 {true,false,true,[]string{"UntagResource"}},{true,true,true,[]string{"UntagResource","TagResource"}},
 }{c:=&sdk.Client{};WrappedUpdate(c,tc.changed,tc.added,tc.removed);if !slices.Equal(c.Calls,tc.want){t.Fatal(c.Calls,tc.want)}}
}
`,
	}
	for path, source := range files {
		path = filepath.Join(dir, path)
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(source), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	cmd := exec.Command("go", "test", "./...")
	cmd.Dir = dir
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("runtime fixture: %v\n%s", err, out)
	}
	index, err := loadProviderIndex(dir)
	if err != nil {
		t.Fatal(err)
	}
	spec := entrypointSpec{kind: "resource", packagePath: providerModulePath + "/internal/service/eventbridgev2", typeName: "aws_eventbridgev2_event_bus", factory: "newEventBusResource"}
	pkg := index.byPath[spec.packagePath][0]
	mappings := map[sdkMethodKey][]apiMethod{}
	for _, name := range []string{"DescribeEventBus", "ListTagsForResource", "TagResource", "UntagResource"} {
		mappings[sdkMethodKey{pkg: sdk, receiver: "Client", method: name}] = []apiMethod{{Service: "fixture", Name: name}}
	}
	for _, tc := range []struct {
		action, inner string
		want          []string
	}{
		{"read", "Read", []string{"DescribeEventBus", "ListTagsForResource"}},
		{"update", "Update", []string{"TagResource", "UntagResource"}},
		{"create", "Update", nil}, {"delete", "Update", nil},
	} {
		roots, err := frameworkTagRoots(index, spec, tc.action)
		if err != nil {
			t.Fatal(err)
		}
		inner := index.prog.FuncValue(pkg.Types.Scope().Lookup(tc.inner).(*types.Func))
		result, err := newAPIMethodAnalyzer(index, mappings, spec.packagePath).collect(append([]*ssa.Function{inner}, roots...))
		if err != nil {
			t.Fatal(err)
		}
		var names []string
		for _, method := range result.methods {
			names = append(names, method.Name)
		}
		if !slices.Equal(names, tc.want) {
			t.Fatalf("%s got %v want %v", tc.action, names, tc.want)
		}
	}
	if err := verifyFrameworkTagSource(dir, spec); err == nil {
		t.Fatal("controlled fixture accepted as upstream evidence")
	}
	spec.packagePath += "/missing"
	if _, err := frameworkTagRoots(index, spec, "update"); err == nil {
		t.Fatal("missing tag helper accepted")
	}
}

func TestNativeFrameworkTagReviewIsBounded(t *testing.T) {
	root := os.Getenv("CLOUDCOVER_TEST_PROVIDER_DIR")
	if root == "" {
		t.Skip("set CLOUDCOVER_TEST_PROVIDER_DIR to the v6.75.0 checkout")
	}
	for _, spec := range []entrypointSpec{
		{kind: "resource", packagePath: providerModulePath + "/internal/service/eventbridgev2", typeName: "aws_eventbridgev2_event_bus", factory: "newEventBusResource"},
		{kind: "resource", packagePath: providerModulePath + "/internal/service/timestreaminfluxdb", typeName: "aws_timestreaminfluxdb_db_backup", factory: "newDBBackupResource"},
	} {
		if !needsFrameworkTagReview(spec) {
			t.Fatal("missed reviewed resource")
		}
		if err := verifyFrameworkTagSource(root, spec); err != nil {
			t.Fatal(err)
		}
		changed := spec
		changed.factory = "changed"
		if !needsFrameworkTagReview(changed) {
			t.Fatal("changed factory evaded review")
		}
		if err := verifyFrameworkTagSource(root, changed); err == nil {
			t.Fatal("changed factory accepted")
		}
		changed = spec
		changed.kind = "list_resource"
		if needsFrameworkTagReview(changed) {
			t.Fatal("unrelated kind affected")
		}
	}
	dir := t.TempDir()
	for path := range reviewedFrameworkTagState {
		body, err := os.ReadFile(filepath.Join(root, path))
		if err != nil {
			t.Fatal(err)
		}
		target := filepath.Join(dir, path)
		if err := os.MkdirAll(filepath.Dir(target), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(target, body, 0o600); err != nil {
			t.Fatal(err)
		}
	}
	if !matchesSourceFiles(dir, reviewedFrameworkTagState) {
		t.Fatal("copied files differ")
	}
	for path := range reviewedFrameworkTagState {
		target := filepath.Join(dir, path)
		body, err := os.ReadFile(target)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(target, append(append([]byte{}, body...), []byte("\n// drift\n")...), 0o600); err != nil {
			t.Fatal(err)
		}
		if matchesSourceFiles(dir, reviewedFrameworkTagState) {
			t.Fatalf("accepted drift in %s", path)
		}
		if err := os.WriteFile(target, body, 0o600); err != nil {
			t.Fatal(err)
		}
	}
}
