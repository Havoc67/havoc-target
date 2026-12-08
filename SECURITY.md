# Security policy

## Status

The contracts in this repository are unaudited examples written to be tested with Havoc. Do not deploy them with
real value. There is no deployment workflow and no deployed instance.

The harnesses mock authorization (`env.mock_all_auths()`), so they do not test who may call each function.

## Reporting a vulnerability

Report privately through GitHub: open the repository's **Security** tab and choose **Report a vulnerability**.
Do not open a public issue. You should get a first response within seven days.

## In scope

- A fixture bug that breaks one of the documented invariants but is not caught by the harnesses.
- A harness that hides a failure (for example by listing an error code that should never occur).

## Out of scope

- Using the example contracts on a live network.
- Problems in the vendored Havoc copy: report those to https://github.com/Havoc67/havoc-crate.
