# How we would like reports written

## Layout and length
- Under one page. Sections in this order: Summary, Impact, Reproduction, Fix.
- Summary is two or three sentences: what is wrong, where (file and function), and who can reach it.

## What every report should state
- The component: `dray-serve`, the relay, the `dray` CLI, the site (`apps/web`), the upload Worker, or the desktop frontend.
- The attacker's starting position, in the terms of threat_model.md: someone on the internet, a share-link holder, a page in the in-app browser, a malicious repository, an agent's output, or a GitHub user who can write a PR comment or issue.
- What they gain, said concretely ("runs a shell command on the server", "reads another account's server list"), and the severity by threat_model.md's scale.
- A reproduction that runs in the built image: a test, a command, or a short script. Name the commit it was run against.

## Style
- Plain language, short sentences, active voice. No marketing words, no hedging.
- One root cause per report. Two bugs reached by one input are two reports.
- Title starts with the component, as in "relay: …" or "dray-serve: …".
- Quote only the lines of code that matter.
