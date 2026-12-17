---
# Copy of code-review@claude-plugins-official (commands/code-review.md at
# c905cd8f), run by .github/workflows/claude-code-review.yml. The plugin
# skips any PR Claude has commented on, so fix pushes went unreviewed; this
# copy re-reviews each push instead, reading the PR's own commits since the
# last review rather than the compare, whose base-branch merges buried them
# (#1976). Changes: step 1, "Re-review mode", the
# sha marker in step 7's comment, `gh api` in allowed-tools, the
# foreground-agents rule, and step 1's Skipped comment.
allowed-tools: Bash(gh issue view:*), Bash(gh search:*), Bash(gh issue list:*), Bash(gh pr comment:*), Bash(gh pr diff:*), Bash(gh pr view:*), Bash(gh pr list:*), Bash(gh api:*), mcp__github_inline_comment__create_inline_comment
description: Code review a pull request, re-reviewing what changed on each push
disable-model-invocation: false
---

Provide a code review for the given pull request.

**Agent assumptions (applies to all agents and subagents):**
- All tools are functional and will work without error. Do not test tools or make exploratory calls. Make sure this is clear to every subagent that is launched.
- Only call a tool if it is required to complete the task. Every tool call should have a clear purpose.

**Run every agent in the foreground and wait for its result.** Never end a reply while an agent is still running: this runs headless, and the run ends at your first final reply, so a reply saying you are waiting ends the review with nothing posted.

To do this, follow these steps precisely:

1. Launch a haiku agent to check if any of the following are true:
   - The pull request is closed
   - The pull request is a draft
   - The pull request does not need code review (e.g. automated PR, trivial change that is obviously correct)

   The agent also returns which condition held, a one-line reason, and the PR's full head sha (`gh pr view <PR> --json headRefOid`).

   If the PR is closed or a draft, stop and do not proceed.

   If it only does not need code review, and `--comment` argument is provided, post this comment with `gh pr comment`, then stop. A run that leaves no comment reads as a broken review, so never skip this one or its marker:

---

## Code review

Skipped: <one-line reason>.

<!-- claude-review sha=<head-sha> -->

---

   Without `--comment`, stop and do not proceed.

   Claude having already commented on this PR is NOT a reason to stop: every push gets reviewed. Instead, the same agent returns Claude's earlier review of this PR, for re-review mode below:
   - Every comment Claude left (author `claude` or `claude[bot]`): top-level ones from `gh pr view <PR> --comments`, and inline ones from `gh api repos/<owner>/<repo>/pulls/<number>/comments --paginate`, using the PR's own owner and repo. For each: file path, line, body, creation time, and for inline ones `original_commit_id`.
   - The last reviewed commit: the full sha from the most recently created of those comments, read from an inline comment's `original_commit_id` or a top-level comment's `<!-- claude-review sha=... -->` marker. None if no comment carries one.

Note: Still review Claude generated PR's.

**Re-review mode.** If step 1 returned any earlier Claude comments, this is a re-review. Get the PR's head sha with `gh pr view <PR> --json headRefOid`. If there is no last reviewed commit, review the whole PR as on a first review. If the head sha is the last reviewed commit, stop without posting anything: that push already has its comment.

   Never judge the push by its newest commit or by the compare's file list. A push often holds a commit of the PR's own followed by a merge of the base branch, and the compare then lists every commit and file the base gained, which buries the PR's commit. Build the incremental diff from the PR's own commits instead:
   1. The PR's own commits, which never include what a merge brought in from the base: `gh api repos/<owner>/<repo>/pulls/<number>/commits --paginate --jq '.[] | "\(.sha) \(.parents | length) \(.parents | map(.sha) | join(" "))"'` (sha, parent count, parents).
   2. Which of those are new: `gh api "repos/<owner>/<repo>/compare/<last-reviewed-sha>...<head-sha>?per_page=100" --paginate --jq '.status, (.commits[] | select(.sha | IN("<sha>", "<sha>", …)) | .sha)'`, the `IN` list holding every sha from 1. If the call fails or the status is not `ahead` (a force-push dropped the last reviewed commit), review the whole PR as on a first review.
   3. Each new commit with one parent is the PR's own work, however small and wherever it sits in the push: get its diff with `gh api -H "Accept: application/vnd.github.diff" repos/<owner>/<repo>/commits/<sha>`. These diffs, oldest first, are the incremental diff.
   4. A new commit with two parents is a merge. Skip what it brought in from the base, but check its conflict resolution: `gh api repos/<owner>/<repo>/compare/<first-parent>...<merge-sha> --jq '.files[] | select(.filename | IN(<the PR's files, from gh pr diff --name-only>)) | .filename + "\n" + (.patch // "")'` shows the merge's changes to files the PR also touches. A hunk there that is not the base branch's own change is a resolution: add it to the incremental diff. No such hunk means a pure merge, which adds nothing.
   5. If the incremental diff is empty, every new commit was a pure merge of the base: skip steps 2 to 6 and post the no-issues comment of step 7 with its marker.

   Otherwise:
   - Steps 3 and 4 get both the full PR diff and this incremental diff. Agents focus on the incremental diff and use the rest as context. Flag an issue outside the incremental diff only when the new changes caused it.
   - Steps 4 and 5 get the list of Claude's earlier findings. Drop any issue an earlier Claude comment already raised, whether its thread is resolved or not: an open one is still on the PR, and a resolved one was fixed or dismissed by the author.

2. Launch a haiku agent to return a list of file paths (not their contents) for all relevant CLAUDE.md files including:
   - The root CLAUDE.md file, if it exists
   - Any CLAUDE.md files in directories containing files modified by the pull request

3. Launch a sonnet agent to view the pull request and return a summary of the changes

4. Launch 4 agents in parallel to independently review the changes. Each agent should return the list of issues, where each issue includes a description and the reason it was flagged (e.g. "CLAUDE.md adherence", "bug"). The agents should do the following:

   Agents 1 + 2: CLAUDE.md compliance sonnet agents
   Audit changes for CLAUDE.md compliance in parallel. Note: When evaluating CLAUDE.md compliance for a file, you should only consider CLAUDE.md files that share a file path with the file or parents.

   Agent 3: Opus bug agent (parallel subagent with agent 4)
   Scan for obvious bugs. Focus only on the diff itself without reading extra context. Flag only significant bugs; ignore nitpicks and likely false positives. Do not flag issues that you cannot validate without looking at context outside of the git diff.

   Agent 4: Opus bug agent (parallel subagent with agent 3)
   Look for problems that exist in the introduced code. This could be security issues, incorrect logic, etc. Only look for issues that fall within the changed code.

   **CRITICAL: We only want HIGH SIGNAL issues.** Flag issues where:
   - The code will fail to compile or parse (syntax errors, type errors, missing imports, unresolved references)
   - The code will definitely produce wrong results regardless of inputs (clear logic errors)
   - Clear, unambiguous CLAUDE.md violations where you can quote the exact rule being broken

   Do NOT flag:
   - Code style or quality concerns
   - Potential issues that depend on specific inputs or state
   - Subjective suggestions or improvements

   If you are not certain an issue is real, do not flag it. False positives erode trust and waste reviewer time.

   In addition to the above, each subagent should be told the PR title and description. This will help provide context regarding the author's intent.

5. For each issue found in the previous step by agents 3 and 4, launch parallel subagents to validate the issue. These subagents should get the PR title and description along with a description of the issue. The agent's job is to review the issue to validate that the stated issue is truly an issue with high confidence. For example, if an issue such as "variable is not defined" was flagged, the subagent's job would be to validate that is actually true in the code. Another example would be CLAUDE.md issues. The agent should validate that the CLAUDE.md rule that was violated is scoped for this file and is actually violated. Use Opus subagents for bugs and logic issues, and sonnet agents for CLAUDE.md violations.

6. Filter out any issues that were not validated in step 5. This step will give us our list of high signal issues for our review.

7. Output a summary of the review findings to the terminal:
   - If issues were found, list each issue with a brief description.
   - If no issues were found, state: "No issues found. Checked for bugs and CLAUDE.md compliance."

   If `--comment` argument was NOT provided, stop here. Do not post any GitHub comments.

   If `--comment` argument IS provided and NO issues were found, post a summary comment using `gh pr comment` and stop.

   If `--comment` argument IS provided and issues were found, continue to step 8.

8. Create a list of all comments that you plan on leaving. This is only for you to make sure you are comfortable with the comments. Do not post this list anywhere.

9. Post inline comments for each issue using `mcp__github_inline_comment__create_inline_comment` with `confirmed: true`. For each comment:
   - Provide a brief description of the issue
   - For small, self-contained fixes, include a committable suggestion block
   - For larger fixes (6+ lines, structural changes, or changes spanning multiple locations), describe the issue and suggested fix without a suggestion block
   - Never post a committable suggestion UNLESS committing the suggestion fixes the issue entirely. If follow up steps are required, do not leave a committable suggestion.

   **IMPORTANT: Only post ONE comment per unique issue. Do not post duplicate comments.**

Use this list when evaluating issues in Steps 4 and 5 (these are false positives, do NOT flag):

- Pre-existing issues
- Something that appears to be a bug but is actually correct
- Pedantic nitpicks that a senior engineer would not flag
- Issues that a linter will catch (do not run the linter to verify)
- General code quality concerns (e.g., lack of test coverage, general security issues) unless explicitly required in CLAUDE.md
- Issues mentioned in CLAUDE.md but explicitly silenced in the code (e.g., via a lint ignore comment)

Notes:

- Use gh CLI to interact with GitHub (e.g., fetch pull requests, create comments). Do not use web fetch.
- Create a todo list before starting.
- You must cite and link each issue in inline comments (e.g., if referring to a CLAUDE.md, include a link to it).
- If no issues are found and `--comment` argument is provided, post a comment with the following format, `<head-sha>` being the PR's full head sha. The marker is how the next re-review finds where this one stopped, so never leave it out. On a re-review, say "No new issues found since `<first 7 chars of last-reviewed-sha>`." instead of "No issues found.", and add one line naming what was reviewed: "Reviewed: `<first 7 chars of each own commit>`." plus "Skipped merges of the base branch: `<first 7 chars of each pure merge>`." when there were any.

---

## Code review

No issues found. Checked for bugs and CLAUDE.md compliance.

<!-- claude-review sha=<head-sha> -->

---

- When linking to code in inline comments, follow the following format precisely, otherwise the Markdown preview won't render correctly: https://github.com/anthropics/claude-code/blob/c21d3c10bc8e898b7ac1a2d745bdc9bc4e423afe/package.json#L10-L15
  - Requires full git sha
  - You must provide the full sha. Commands like `https://github.com/owner/repo/blob/$(git rev-parse HEAD)/foo/bar` will not work, since your comment will be directly rendered in Markdown.
  - Repo name must match the repo you're code reviewing
  - # sign after the file name
  - Line range format is L[start]-L[end]
  - Provide at least 1 line of context before and after, centered on the line you are commenting about (eg. if you are commenting about lines 5-6, you should link to `L4-7`)
