import json
import pathlib
import subprocess
import sys
import tempfile
import textwrap
import unittest

from analyzer import analyze_file


class AnalyzerTests(unittest.TestCase):
    def analyze(self, source):
        with tempfile.TemporaryDirectory() as directory:
            path = pathlib.Path(directory) / "project.py"
            path.write_text(textwrap.dedent(source).lstrip("\n"), encoding="utf-8")
            return analyze_file(path)

    def analyze_project(self, files):
        helper = pathlib.Path(__file__).parent
        script = (helper / "analyzer.py").read_text(encoding="utf-8")
        script += "\n" + (helper / "resolve.py").read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            for relative, source in files.items():
                path = root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(textwrap.dedent(source).lstrip("\n"), encoding="utf-8")
            process = subprocess.run(
                [sys.executable, "-I", "-B", "-", directory],
                input=script, capture_output=True, text=True, check=True,
            )
            result = json.loads(process.stdout)
        for diagnostic in result.get("diagnostics", []):
            diagnostic["path"] = pathlib.Path(diagnostic["path"]).relative_to(root).as_posix()
        return result

    def calls(self, result):
        return [
            (entry["service"], entry["method"], entry["api_version"])
            for entry in result["candidates"]
        ]

    def test_tracks_imports_sessions_clients_and_operation_aliases(self):
        result = self.analyze("""
            import boto3 as aws
            import boto3.session as sessions
            from boto3 import client as make_client
            from boto3 import session as session_module
            from boto3.session import Session as NewSession

            session = sessions.Session(profile_name="read-only")
            s3 = session.client("s3")
            alias = s3
            read = alias.get_object
            read(Bucket="example", Key="readme")
            aws.Session().client("sqs").list_queues()
            make_client(service_name="sts").get_caller_identity()
            NewSession().client("sns").list_topics()
            session_module.Session().client("ec2").describe_instances()
        """)
        self.assertEqual(result["diagnostics"], [])
        self.assertEqual(self.calls(result), [
            ("s3", "get_object", None),
            ("sqs", "list_queues", None),
            ("sts", "get_caller_identity", None),
            ("sns", "list_topics", None),
            ("ec2", "describe_instances", None),
        ])
        self.assertEqual(result["candidates"][0]["lineno"], 11)
        self.assertEqual(result["candidates"][0]["col_offset"], 0)

    def test_respects_nested_scopes_shadowing_and_reassignment(self):
        result = self.analyze("""
            import boto3 as aws

            def closure():
                session = aws.Session()
                def inner():
                    session.client("dynamodb").list_tables()

            def handler():
                return late_client.list_buckets()
            late_client = aws.client("s3")

            def shadowed(aws):
                aws.client("s3").get_object()

            def assigned_later():
                aws.client("s3").get_object()
                import some_other_sdk as aws

            def globals_then_locals():
                aws = some_other_sdk
                def inner():
                    global aws
                    aws.client("sqs").list_queues()

            class Scopes:
                custom = aws.client("sns")
                custom.list_topics()

                def method(self):
                    custom.list_topics()

            client = aws.client("s3")
            other = client
            client = something_else
            client.put_object()
            [client.get_object() for client in some_other_clients]
            other.delete_object()
        """)
        self.assertEqual(result["diagnostics"], [])
        self.assertEqual(self.calls(result), [
            ("dynamodb", "list_tables", None),
            ("s3", "list_buckets", None),
            ("sqs", "list_queues", None),
            ("sns", "list_topics", None),
            ("s3", "delete_object", None),
        ])

    def test_reports_dynamic_and_opaque_uses(self):
        result = self.analyze("""
            import boto3
            dynamic = boto3.client(service_from_config)
            dynamic.list_buckets()
            boto3.resource("s3").Bucket("example")
            client = boto3.client("s3")
            getattr(client, operation_name)()
            cache["client"] = client
            client.get_object = other_function
            client.get_object()
        """)
        self.assertEqual(self.calls(result), [])
        self.assertEqual(
            [(diagnostic["lineno"], diagnostic["message"]) for diagnostic in result["diagnostics"]],
            [
                (2, "boto3 client service name must be a string literal"),
                (4, "boto3 resources are unsupported by static analysis"),
                (6, "boto3 value used indirectly cannot be analyzed statically"),
                (7, "boto3 value used indirectly cannot be analyzed statically"),
                (8, "boto3 value modified indirectly cannot be analyzed statically"),
            ],
        )

    def test_reports_ambiguous_targets_and_keeps_consistent_branches(self):
        result = self.analyze("""
            import boto3

            if config:
                client = boto3.client("s3")
            else:
                client = boto3.client("s3")
            client.list_buckets()

            if config:
                client = boto3.client("sns")
            client.get_object()
        """)
        self.assertEqual(self.calls(result), [("s3", "list_buckets", None)])
        self.assertEqual(result["diagnostics"], [{
            "lineno": 11,
            "col_offset": 0,
            "message": "boto3 call target cannot be determined statically",
        }])

    def test_accounts_for_loop_carried_client_rebindings(self):
        result = self.analyze("""
            import boto3
            client = boto3.client("lambda")
            next_client = client
            for arn in arns:
                client.tag_resource(Resource=arn)
                client = next_client
                next_client = boto3.client("dynamodb")
            for bucket in buckets:
                s3 = boto3.client("s3")
                s3.list_objects_v2(Bucket=bucket)
        """)
        self.assertEqual(self.calls(result), [("s3", "list_objects_v2", None)])
        self.assertEqual(result["diagnostics"], [{
            "lineno": 5,
            "col_offset": 4,
            "message": "boto3 call target cannot be determined statically",
        }])

    def test_accounts_for_rebindings_before_an_exception(self):
        result = self.analyze("""
            import boto3
            client = boto3.client("lambda")
            try:
                client = boto3.client("dynamodb")
                raise RuntimeError
                client = boto3.client("lambda")
            except RuntimeError:
                client.tag_resource(Resource=arn)
        """)
        self.assertEqual(self.calls(result), [])
        self.assertEqual(result["diagnostics"], [{
            "lineno": 8,
            "col_offset": 4,
            "message": "boto3 call target cannot be determined statically",
        }])

    def test_reports_known_clients_imported_from_a_local_module(self):
        result = self.analyze_project({
            "clients.py": """
                import boto3
                s3 = boto3.client("s3")
                unrelated = other_library()
            """,
            "app.py": """
                import clients
                from clients import s3 as client
                from clients import unrelated
                from third_party import s3
                client.get_object(Bucket="example", Key="readme")
                clients.s3.list_buckets()
                clients.unrelated.get_object()
                unrelated.get_object()
                s3.get_object()
                client = unrelated
                client.get_object()
                if switch:
                    import clients as fallback
                fallback.unrelated.get_object()
            """,
        })
        self.assertEqual(result["calls"], [])
        self.assertEqual(result["diagnostics"], [
            {
                "path": "app.py",
                "line": line,
                "column": 1,
                "message": "boto3 client imported from a local module cannot be analyzed statically",
            }
            for line in (5, 6)
        ])

    def test_reports_known_clients_from_qualified_and_relative_imports(self):
        result = self.analyze_project({
            "package/__init__.py": "",
            "package/clients.py": """
                from boto3 import Session
                dynamo = Session().client("dynamodb")
            """,
            "package/app.py": """
                from .clients import dynamo
                import package.clients
                import package.clients as clients
                dynamo.list_tables()
                package.clients.dynamo.list_tables()
                clients.dynamo.list_tables()
                from ..package.clients import dynamo as invalid
                invalid.list_tables()
            """,
        })
        self.assertEqual(result["calls"], [])
        self.assertEqual(
            [(item["path"], item["line"]) for item in result["diagnostics"]],
            [("package/app.py", 4), ("package/app.py", 5), ("package/app.py", 6)],
        )

    def test_reports_local_clients_accessed_through_imported_submodules(self):
        result = self.analyze_project({
            "package/__init__.py": "",
            "package/clients.py": """
                import boto3
                storage = boto3.client("s3")
                other = ordinary_object()
            """,
            "package/consumer.py": """
                from . import clients as aws
                aws.storage.list_buckets()
                aws.other.list_buckets()
                from .. import clients as invalid
                invalid.storage.list_buckets()
            """,
            "main.py": """
                from package import clients
                clients.storage.get_object(Key="hello")
                from unrelated import clients as other
                other.storage.get_object()
            """,
        })
        self.assertEqual(result["calls"], [])
        self.assertEqual(
            [(item["path"], item["line"]) for item in result["diagnostics"]],
            [("main.py", 2), ("package/consumer.py", 2)],
        )
        for item in result["diagnostics"]:
            self.assertIn("client imported from a local module", item["message"])

    def test_local_boto3_shadow_is_not_counted_as_an_export(self):
        result = self.analyze_project({
            "boto3.py": 'raise RuntimeError("must not execute local shadow")',
            "clients.py": """
                import boto3
                s3 = boto3.client("s3")
            """,
            "app.py": """
                from clients import s3
                s3.list_buckets()
            """,
        })
        self.assertEqual(result["calls"], [])
        self.assertEqual(result["diagnostics"], [])

    def test_tracks_literal_api_versions(self):
        result = self.analyze("""
            import boto3
            boto3.client("s3", "us-west-2", "2006-03-01").list_buckets()
            boto3.Session().client("sqs", api_version="2012-11-05").list_queues()
            boto3.client("sns", api_version=None).list_topics()
            boto3.client("s3", api_version=config.version).list_buckets()
            boto3.client("s3", **config).list_buckets()
        """)
        self.assertEqual(self.calls(result), [
            ("s3", "list_buckets", "2006-03-01"),
            ("sqs", "list_queues", "2012-11-05"),
            ("sns", "list_topics", None),
        ])
        self.assertEqual(
            [diagnostic["lineno"] for diagnostic in result["diagnostics"]],
            [5, 6],
        )

    def test_parses_without_executing_source_and_reports_syntax_errors(self):
        result = self.analyze("""
            raise RuntimeError("this source must not execute")
            from boto3 import client
            client("sts").get_caller_identity()
        """)
        self.assertEqual(self.calls(result), [("sts", "get_caller_identity", None)])
        self.assertEqual(result["diagnostics"], [])

        result = self.analyze("client = (")
        self.assertEqual(self.calls(result), [])
        self.assertEqual(result["diagnostics"][0]["lineno"], 1)
        self.assertIn("cannot read or parse Python source", result["diagnostics"][0]["message"])


if __name__ == "__main__":
    unittest.main()
