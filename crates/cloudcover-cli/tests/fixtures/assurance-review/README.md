Locked real Go SDK dependencies support controlled CLI source fixtures; clients
are analyzed, never executed. S3-only controls remove the Assurance requirement.
JS tests use controlled declarations and the existing locked TypeScript fixture.

Before Assurance mapping data is present, all Assurance SDK calls must remain
unsupported. When the immutable SDK refresh data is supplied, three held calls
must reject whole policies, unrelated Assurance calls must succeed, and unknown
operations must remain unresolved. No test is skipped in either state. Local
previews separately exercise the exact bot data heads and real SDK packages.
