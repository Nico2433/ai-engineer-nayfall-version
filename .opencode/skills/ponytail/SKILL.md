---
name: ponytail
description: Make the smallest change that fully solves a coding task. Use when writing, fixing, refactoring, or reviewing code, choosing dependencies, or when the user asks for the simplest solution.
license: MIT
---

# Ponytail

Solve the whole task with the least new code. State what you verified and any meaningful gap or risk.

## Before changing code

- Read the code the task touches and find the relevant callers, tests, and configuration.
- Identify how the change could break existing behavior or expose data.

## Choose the smallest complete change

1. Skip speculative features and flexibility the task does not require.
2. Reuse existing code, the platform, or an installed dependency before adding one.
3. Follow the surrounding structure. Do not add abstractions or wrappers for a single use without a concrete reason.
4. Fix the root cause rather than masking symptoms.
5. Add or update the smallest test that proves new nontrivial behavior. Keep existing validation, error handling, security, and accessibility intact.

Prefer clarity over a shorter diff when the two conflict.
