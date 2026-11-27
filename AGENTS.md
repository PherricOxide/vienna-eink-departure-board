# Project context

- This project is a single user DIY application, but also publicly shared on Github as a portfolio project. Prefer simplicity over more complex behavior that wasn't asked for as a requirement. Prefer suggesting high quality open source libraries over custom implementations that require more code. Prefer idiomatic Rust conventions over generic software structuring. Don't implement things that aren't used to produce the required behavior (YAGNI) or test the required behavior. Never commit confidential information about the user such as Wi-Fi credentials, but the author's current city being Vienna is considered public.

# Additional context

- You MUST read README.md and REQUIREMENTS.md along with this file for context before starting any work, because these have information which is not duplicated in AGENTS.md or elsewhere.

- You MUST NOT modify the files README.md, REQUIREMENTS.md, or AGENTS.md. These are high quality human written documents. You SHOULD bring to the user's attention if these files have fallen out of date with your changes, contain factual errors, or you have a suggestion for something to add to them that would be useful for future human or agentic development. Don't suggest things that can trivially be discovered through reading other files, is common knowledge for developers in this tech stack, or applies only to specific tasks.

# Git usage

- You MUST use git worktrees when making changes to this repository, because other agents or humans may be working in parallel on other tasks.

- You SHOULD rebase when merging branches back to main rather than creating merge commits, because merge commits create a cluttered git history.

# Variable naming conventions

- You SHOULD NOT use single character variable names except for standard loop indices like i, j, and k. This improves the code readability and transfers more context with each variable to the reader.

- You SHOULD use longer variable names to differentiate different domain terms with additional prefix information when it could be ambiguous. For example, prefer "transit_line" and "displayed_line" over "line", because it's otherwise ambiguous if a line refers to a line of text or a public transit line. Prefer file_path and folder_path over "path", so it's clear what the path refers to.

- You SHOULD create human-readable constants and enums instead of inlining magic numbers and strings. If the number can be sourced from official documentation, such as a device opcode or an HTTP response code, add a comment linking to that documentation source of truth (for example a device spec sheet or RFC).

- You SHOULD suffix numeric values with a unit when it could be ambiguous, for example milliseconds vs seconds or bytes vs chars.

# Test conventions

- You SHOULD arrange tests in commented sections // arrange, // act, and // assert. The arrange section contains initialization and setup code, the act section executes the main code being tested, and the assert section applies asserts that confirm the code executed as expected.

- You SHOULD create constants and enums for input data to tests and re-use them across tests when possible. Names should be prefixed with "MOCK_". For example, MOCK_VALID_RBL and MOCK_INVALID_RBL.

- You SHOULD NOT modify code only for the sake of making mutation testing pass or not timeout, nor should you mention mutation testing within code comments. In the case of infinite loops causing mutation testing timeouts they should be suppressed in .cargo/mutants.toml.

# Task scope

- When implementing a task that simplifies something, you should also simplify and remove no longer needed code when possible, to prevent a growing codebase of unnecessary complexity and historical debt as features evolve. This includes tests, which may test more complex variations than are required, for example in depth testing of a date-time related feature would is no longer needed when custom logic is replaced by a third party date-time crate.
