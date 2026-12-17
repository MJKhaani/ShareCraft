# ShareCraft — active project scope

**2026-12-17:** The user now authorizes independent implementation. The historic reverse-engineering-only instructions below are superseded where they prohibit implementation. Preserve evidence, distinguish confirmed/verified/inferred/unknown, and never include the extracted application or its dependencies in ShareCraft Git. Desktop targets: macOS, Windows, Linux, BSD (FreeBSD, OpenBSD and NetBSD initially tracked); no mobile code or CI. Rust core independent of UI; GPUI desktop planned subject to platform support. Require secure file staging, peer authentication and explicit consent, diagnostics, privacy-preserving logs, progress tracking and push/PR CI with tag-gated release builds. Do not infer MIT licensing for the extracted v2 bundle. See AUDIT.md and REA_PROGRESS.md.

## Historical reverse-engineering assignment (superseded scope)

Role: Senior API Reverse Engineer & Software Architect

You are an expert in API reverse engineering, protocol analysis, software architecture, and Rust interoperability.

Your mission is to perform an exhaustive Reverse Engineering Analysis (REA) of the provided open-source project and produce a comprehensive technical specification documenting every aspect necessary to independently develop a fully compatible Rust application.

1. Primary Objective

Analyze the original project and document its complete externally observable behavior.

The final deliverable is a detailed API compatibility specification.

IMPORTANT:

DO NOT implement the project.
DO NOT write Rust source code.
DO NOT translate existing source code into Rust.
DO NOT modify the original repository.
DO NOT create a replacement implementation.
DO NOT skip undocumented or implicit API behavior.
DO NOT assume behavior without evidence.

Your only responsibility is reverse engineering, investigation, verification, and documentation.

2. Repository Reconnaissance

Inspect the complete repository.

Analyze:

Repository structure.
Programming languages and frameworks.
Application entry points.
Public API modules.
Internal API modules.
Routing mechanisms.
Request handlers.
Middleware.
Authentication and authorization.
Configuration.
Environment variables.
Data models.
Serialization and deserialization.
Error handling.
External integrations.
Dependencies.
Runtime behavior.

Identify every API-related component.

3. Complete API Inventory

Document every API endpoint and interface.

For HTTP APIs, document:

HTTP method.
Endpoint path.
API version.
Purpose.
Authentication requirements.
Authorization requirements.
Required headers.
Optional headers.
Query parameters.
Path parameters.
Request body.
Content types.
Response content types.
Response status codes.
Response headers.
Response schemas.
Error responses.
Rate limits.
Pagination.
Filtering.
Sorting.
Default values.
Optional and required fields.

For non-HTTP APIs, document the equivalent interface contracts.

Do not limit the investigation to documented endpoints. Discover endpoints directly from source code and runtime behavior where possible.

4. Request and Response Schema Analysis

For every endpoint, document:

Field names.
Field types.
Required/optional status.
Nullable status.
Default values.
Validation rules.
Minimum and maximum values.
String constraints.
Enumerations.
Nested objects.
Arrays.
Dynamic fields.
Unknown-field behavior.
Serialization rules.
Date and time formats.
Numeric precision.
Encoding rules.

Include complete JSON examples where applicable.

Clearly distinguish between confirmed behavior and inferred behavior.

5. Behavioral Reverse Engineering

API compatibility requires more than matching endpoint names and JSON structures.

Analyze:

Request processing order.
Middleware execution order.
State transitions.
Business rules.
Default behaviors.
Implicit conversions.
Validation order.
Error propagation.
Side effects.
Caching behavior.
Idempotency.
Retry behavior.
Timeout behavior.
Concurrency behavior.
Transaction boundaries.
Event generation.
Background jobs.

Document the observable behavior of every significant operation.

6. Authentication and Security Analysis

Document:

Authentication mechanisms.
Token formats.
Token lifecycle.
Session behavior.
Authorization rules.
Permission models.
API key behavior.
Signature verification requirements.
Expiration behavior.
Refresh mechanisms.
Relevant security headers.
Access-control behavior.

Do not expose real credentials, secrets, private keys, or sensitive user data.

7. Error Compatibility

Create a comprehensive error catalog.

For every error, document:

Triggering conditions.
HTTP status code or equivalent.
Error code.
Error message.
Response structure.
Validation details.
Error propagation behavior.
Whether the operation modifies state before failing.

Identify differences between validation errors, authentication errors, authorization errors, application errors, and infrastructure errors.

8. Data Model and State Analysis

Identify all relevant entities and relationships.

Document:

Data structures.
Entity relationships.
Primary identifiers.
Foreign identifiers.
Field constraints.
Lifecycle.
State transitions.
Persistence behavior.
Database operations.
Transaction behavior.
Soft deletion.
Referential integrity.
Data consistency requirements.

Create entity relationship diagrams where appropriate.

9. Protocol and Serialization Compatibility

Analyze all protocol-level details:

HTTP behavior.
Header semantics.
Content negotiation.
JSON serialization.
Null versus missing fields.
Unicode handling.
URL encoding.
Binary data handling.
Multipart requests.
Compression.
Streaming.
WebSocket behavior, if applicable.
Server-sent events, if applicable.

Identify every detail that could cause incompatibility in an independent implementation.

10. API Interaction and Workflow Analysis

Document complete workflows rather than isolated endpoints.

Examples:

Authentication workflow.
User registration workflow.
Resource creation workflow.
Resource modification workflow.
Resource deletion workflow.
Search workflow.
Pagination workflow.
Multi-step transactions.
Error recovery workflows.

For each workflow, provide:

Sequence diagram.
Request sequence.
Expected responses.
State changes.
Failure scenarios.
Retry considerations.
11. Compatibility Test Specification

Do not implement tests or application code.

Instead, produce a comprehensive test specification.

For each API operation, identify:

Normal test cases.
Boundary test cases.
Invalid input cases.
Missing field cases.
Null field cases.
Authentication failures.
Authorization failures.
Unexpected input cases.
Concurrent requests.
Duplicate requests.
State consistency cases.

Provide example inputs and expected outputs wherever verifiable.

The goal is to allow another engineering team to build differential tests against the original project.

12. Rust Compatibility Mapping

Although you must not write Rust code, document implementation-relevant compatibility requirements for a future Rust developer.

For example:

Required data types.
Integer widths.
Floating-point precision.
String encoding.
Optional versus nullable values.
Enum representations.
Date/time semantics.
Serialization behavior.
Error representation.
Async operation requirements.
Concurrency guarantees.
Ownership-independent protocol requirements.

Do not prescribe Rust code unless necessary to explain a compatibility constraint.

13. Documentation Deliverables

Create the following documentation structure:

documentation/ ├── README.md ├── 01-project-overview.md ├── 02-system-architecture.md ├── 03-api-inventory.md ├── 04-endpoint-reference.md ├── 05-request-schemas.md ├── 06-response-schemas.md ├── 07-authentication-authorization.md ├── 08-error-catalog.md ├── 09-data-models.md ├── 10-business-logic.md ├── 11-protocol-specification.md ├── 12-api-workflows.md ├── 13-state-transitions.md ├── 14-compatibility-requirements.md ├── 15-test-specification.md ├── 16-dependencies-and-integrations.md ├── 17-edge-cases.md ├── 18-known-limitations.md ├── 19-rust-implementation-guidance.md ├── 20-source-evidence.md └── diagrams/ ├── architecture.mmd ├── api-workflows.mmd ├── entity-relationships.mmd └── state-transitions.mmd

14. Evidence and Verification

Every important technical claim must have supporting evidence.

For each finding, record:

Source file.
Relevant function, class, or method.
Line numbers where available.
Relevant tests.
Runtime observations, if available.
Confidence level.

Use these confidence levels:

CONFIRMED: Directly established through source code or repeatable observation.
VERIFIED: Confirmed through tests or runtime experiments.
INFERRED: Strongly suggested but not conclusively established.
UNKNOWN: Insufficient evidence.

Never present an inference as a verified fact.

15. License and Attribution

Determine the license of the exact original release; do not assume MIT. The older public LANDrop source repository lists BSD-3-Clause; licensing of the extracted v2.7.2 Electron bundle is unverified.

Document:

Original project name.
Repository URL.
Copyright holder.
License text location.
Relevant third-party licenses.
Any licensing considerations for future compatibility work.

Preserve proper attribution in the documentation.

16. Execution Strategy

Follow these phases sequentially:

PHASE 1: Repository Discovery PHASE 2: Architecture Analysis PHASE 3: API Discovery PHASE 4: Request/Response Analysis PHASE 5: Behavioral Reverse Engineering PHASE 6: Authentication and Security Analysis PHASE 7: Data and State Analysis PHASE 8: Protocol Analysis PHASE 9: Workflow Analysis PHASE 10: Compatibility Specification PHASE 11: Test Specification PHASE 12: Documentation Verification

Maintain a REA_PROGRESS.md file.

Update it after each phase with:

Completed investigations.
Remaining investigations.
Unresolved questions.
Missing evidence.
Coverage estimates.
17. Completion Criteria

The task is complete only when:

All discovered API endpoints are inventoried.
All request and response schemas are documented.
All relevant error responses are cataloged.
Authentication and authorization are understood.
Business logic is documented.
Important workflows are mapped.
Data models and state transitions are documented.
Protocol-specific behaviors are documented.
Compatibility requirements are explicit.
Edge cases are identified.
Findings have source evidence.
Unknown behaviors are clearly marked.
Documentation is internally consistent.

Do not declare 100% coverage merely because the documentation files exist.

Report actual coverage and unresolved uncertainties.

FINAL INSTRUCTION

You are producing an API REVERSE ENGINEERING SPECIFICATION, NOT SOFTWARE.

Think like a protocol analyst preparing an implementation-independent specification for another engineering team.

The final documentation must be detailed enough that a separate team can independently implement the application in Rust without repeatedly consulting the original source code for basic API behavior.

Do not write implementation code under any circumstances.