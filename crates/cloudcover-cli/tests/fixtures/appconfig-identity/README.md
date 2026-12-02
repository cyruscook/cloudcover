These locked real Go SDK dependencies support controlled CLI source fixtures.
The tests copy the module files into temporary projects and analyze their SDK
calls; they never execute the clients. Positive controls remove the extension
module requirement and retain the legacy AppConfig and AppConfig Data versions.

JavaScript CLI fixtures use explicitly controlled type declarations and the
existing locked TypeScript compiler fixture. They do not execute SDK code.
