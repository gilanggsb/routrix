# Security Policy

Routrix is early software (`0.1.x`). Only the latest commit on the default branch
gets security fixes.

## Reporting a vulnerability

Please do not open a public issue for a security problem.

Use GitHub private vulnerability reporting instead: open the **Security** tab of
the repository and choose **Report a vulnerability**. Include:

- what the problem is and which part of Routrix it affects,
- steps to reproduce it,
- the impact you expect.

You can expect a first answer within about 7 days.

## Scope notes

- Routrix listens on `127.0.0.1` by default. Put it behind a TLS reverse proxy if you
  expose it to a network. See [docs/deployment.md](docs/deployment.md).
- Keep `master.key` and `auth.json` private. Back up `master.key` together with the
  database, because secrets cannot be read without it.
- The optional [update helper](deploy/README.md#update-from-settings) runs as root on the
  host. It trusts releases signed by this repository's release workflow on `main`, so
  someone who takes over the GitHub repository or its CI could sign a bad release.
- Change the default password at first login.
