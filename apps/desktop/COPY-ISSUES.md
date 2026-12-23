# Issue tracker — every string, for review

Every user-facing string the issue integrations add, with where it is drawn and
why it says what it says. Nothing here is settled: mark up anything and I'll
change it in one pass.

The one rule holding across the whole list: the surface says **issue**, never
Linear or GitHub — except where the reader is being asked about one of them
specifically (a connect form, and a failure that tracker itself caused).
Trackers are pluggable; the vocabulary did not change when the second one
landed, which is the whole of what that rule bought.

---

## Sidebar

**Nav row, below "New task"**

> Issues

Always drawn, connected or not. The page is where connecting happens, so hiding
it until connected would hide its own entrance.

---

## Issues page — nothing connected yet

> Pick your issue tracker

A row each, GitHub, Linear and GitLab first, then plugins. Under the name, where
there is something to say:

> Signed in as <maya-k>
> Plugin by <monorepo-labs>
> Plugin

The last is one added from a folder, with nobody named in it. The button is **Use** where there is nothing to fill in, `gh` or `glab`
being signed in already, and **Connect** everywhere else.

> Use
> Connect

Three plugins show, then

> Show <5> more

And for a tracker nobody has made a plugin for, a prompt for the reader's own AI:

> Copy prompt to build a tracker integration

**When nothing could be read at all**

> Couldn't read your issue trackers.
> Retry

---

## Connecting one

One dialog, from the first screen, Settings and a signed-out tracker alike.

> Connect <Jira>

**A plugin** says who made it under the title, added yet or not, and nothing
more: no warning and no "Reviewed by Dray". The mark beside the name opens its
code, where there is an address for it.

> by <monorepo-labs>
> View source
> Plugin from a folder

**One not added yet** asks first:

> Cancel / Add and continue
> Adding…

**Its fields**, a label each and nothing under it, in the plugin's own words.
Linear's one field is **API key**.

> <Site>
> <Field> (optional)
> Get it
> Cancel / Connect
> Checking…

**Get it** and the field are both off while the page they need is built from
another field still empty. A refusal is the plugin's own sentence, since it alone
knows which value is the wrong one, and it carries what a hint would have said.
Linear's:

> Paste a Linear API key first.
> Linear rejected that key. Check it was copied whole and has not been revoked.
> Could not reach Linear: {detail}

**GitHub and GitLab** have no field, their sign-in being their own CLI's:

> Run `gh auth login` in a terminal. Get gh
> Run `glab auth login` in a terminal. Get glab
> Check again
> Not signed in to <GitHub> yet.

---

## Issues page — connected

**The title**, first in the row, is the tracker on the page and the menu to
another. It lists only what is connected, each with whose account it is:

> Jira
> <pennant.example>, as <Maya Kowalski>
> Signed out. Connect it again
> Add a tracker

One pick for the whole app, never a merged list: it moves the composer's `#` menu
too, which draws the same trackers as marks in its header. Merging them would put
unrelated workspaces under one set of headings with no ordering meaning anything
across them.

**A tracker whose CLI was signed out since** has a page of its own:

> <GitHub> is signed out.
> Connect it again

**Scope chips**

> Assigned to me
> Created

The two questions worth one press: what is mine to do, and what did I ask for.
"Assigned to me" spelled out rather than "Assigned", which on its own leaves the
reader to guess assigned *to whom*.

**Under GitHub the second one is different**, because the list is already one
repository:

> Assigned to me
> All

"Created" narrows a list the reader has already narrowed by hand, down to the
handful they happened to open themselves — a smaller question than anybody opens
this page to ask. Where Linear's list is a whole workspace and "everything"
there is a firehose, one repository's open issues is exactly the useful list.

**With no repository picked**, the list is one search across GitHub (#2048), and
"All" there would be everybody's issues, so the pair is

> Involves me
> Assigned to me

"Involves me" leads and is the default: GitHub's `involves:@me`, the question the
pull requests page asks. Picking a repository lands on "Assigned to me", and
picking All repositories lands back on "Involves me": each view's own default.

**Search field placeholder**

> Search <Jira>

**Linear's filter menu** (behind the sliders icon; hidden entirely when there is nothing
left to narrow by — a team or project list with one entry is not offered)

> Team
> All teams
> Project
> All projects

**Every other tracker wears its narrowings on the row**: the repository or
project, then type and label.

> Project
> All projects
> Type
> Any type

**Label control**, on the row beside the repository — a tag glyph and the word
until one is picked, then that label's own colour as a dot beside its name

> Label
> All labels

Labels belong to the *repository*, so the options are re-read whenever the
repository pick moves, and a repository pick clears the label with it. Drawn
only where the repository has labels. Linear has labels too and is deliberately
not offered them: its narrowings are team and project, and a third axis would be
a control added to the tracker that needs it least.

**State switch**, on the left beside the scope chips, GitHub and GitLab only

> Open
> Closed

**Repository control**, on the filter row, wearing GitHub's mark and the
repository's name on its face — lit like a scope chip once set

> All repositories
> dray

The value *is* the answer to "what am I looking at", which is why this one wears
its name where the controls beside it are glyphs. Buried in the filter menu it
was both invisible when set and unfindable when not. **The owner is dropped from
the trigger**: it is the same word for most of the list and is only ever needed
to tell two same-named repositories apart, which is a question asked where the
pick is made, and the menu is one click away. The rows are `owner/repo`:
"All repositories" first, then the attached projects' repositories, then every
other one the GitHub account can see, newest push first (#2048). With all of
them picked, each row names its repository beside its title.

**What the page *is* stays left; what narrows it goes right.** The scope chips
are a pick out of a fixed pair, where the controls on the right each carry a
value and grow as wide as it is — interleaved, they pushed the chips a different
distance from the edge on every repository. Refresh closes the row without
joining that group, acting on the page rather than narrowing it.

The rows and the panel both draw a label in the colour the repository gave it
— a label has no meaning apart from that colour, unlike a status, which folds
onto a fixed vocabulary. A row draws at most three, and drops them on a narrow
pane: past three they stop being information and start being a second title.

**Only two settled headings under GitHub**, and no Cancelled. GitHub files "not
planned" as a *reason* on its one closed state rather than as a state of its
own, so a heading for it was a permanent empty row and a menu row for a
distinction nothing else here reads. A not-planned issue is closed, and that is
what the page says.

**Group headers** — the state buckets, in this order, count beside each

> In Progress
> Triage
> Todo
> Backlog
> Done
> Cancelled
> Other

Grouped on the state's *kind*, not its name, so a team that calls its in-progress
column "Shipping" still lands under In Progress. "Other" only ever holds a state
Linear added that we don't model.

**Under GitHub there are no headings at all.** It has two states where this
names six, so grouping by them drew one list under an "Open" heading with a
permanently-collapsed "Closed" beneath it — a switch wearing a costume. The
switch is on the filter row instead (above), and the rows are drawn flat.

> Open
> Closed

Closed work is a different question rather than the tail of this one, so asking
it swaps the list rather than growing it. **And there is no Cancelled**: GitHub
files "not planned" as a *reason* on its one closed state rather than as a state
of its own, so it is neither a heading nor a status-menu row. A not-planned
issue is closed, and that is what the page says.

**Done and Cancelled are always drawn and always start closed** under Linear,
and nothing is fetched for them until one is opened. Until then they carry no count — a zero
would be a claim, not a blank. While the read is out:

> Reading…

And when a group turns out to hold nothing:

> Nothing here.

**Empty list** — one per way of coming up empty, since collapsing them would
leave the reader unable to tell a filter that matched nothing from a half of the
workspace that is genuinely clear

> No issue matches that.
> No closed issues in this repository.
> Nothing closed is assigned to you.
> Nothing you filed is open.
> No open issues in this repository.
> Nothing assigned to you.
> Nothing open involves you.
> Nothing closed involves you.
> No open issues.
> No closed issues.

The last two are GitHub's with no repository picked. There is no "choose a
repository" state any more (#2048): no pick is every repository.

**Failed read, above the list** (what was already read stays on screen)

> Linear no longer accepts the saved key.
> Connect it again
> Could not reach Linear.
> No issue tracker connected.

**The same three under GitHub**, whose sign-in is `gh`'s and never pasted here

> GitHub refused that read. Sign in again with `gh auth login`.
> Could not reach GitHub.
> Not signed in to GitHub. Run `gh auth login`.

**And one that is neither tracker's**, answered when the GitHub half is asked
for issues with no repository named — reachable from the CLI rather than from
this page, which draws its own sentence above instead

> Pick a repository

**The foot of a long list.** A page lands in every status heading at once, so it
is asked for by hand, from a bar that never scrolls away:

> <100> loaded
> Load 100 more
> Loading more
> <312> issues
> Retry

A failure draws in the bar, in the tracker's own words, and leaves the rows.

**New issue**, at the end of the row

> New issue

---

## New issue

> <Jira>
> Pick a project / Pick a repository / Pick a team
> Title
> Description
> Type · Priority · Labels
> Cancel / Create issue
> Creating…

A field the tracker has none of isn't drawn. A refusal is the tracker's own
sentence, with a button out to it, since it may want a field Dray doesn't have:

> Open <Jira>

**No answer came back.** The issue may be there all the same:

> <Jira> didn't answer, so this may have been created. Look there before you try again.

---

## Commenting

At the end of an opened issue's conversation. The button shows once there is
something to post, and a refusal leaves the words where they are.

> Add a comment
> Comment
> Posting…
> <Jira> didn't answer, so this may have been posted. Look there before you try again.

---

**Icon labels** (screen readers and tooltips)

> Refresh   ⌘R
> Filters

Refresh sits at the far right of the chip row, not among the chips: it acts on
the whole page rather than narrowing it. ⌘R reaches it while the page is up, the
same chord that re-reads the right panel — it means "re-read what I am looking
at", never a specific thing.

---

## Composer

**Placeholder, new task, tracker connected**

> Describe a task. #issues. @files. /skills and commands.

**Placeholder, new task, nothing connected**

> Describe a task. @files. /skills and commands.

`#` is named only where it would do something. Offered to someone unconnected,
it teaches them the app is broken rather than that they haven't set it up.

**Picker header, on `#`**

> Issues

**The tracker chips ride that menu's own header**, where both are connected —
the same two marks the page draws, and pressing one moves the page too.

**Under GitHub the picker reads this session's own repository and nothing
else**, since the composer already knows which one it is in where the page has
to be told — and it reads **every** open issue there rather than only those
assigned to the reader, since one repository is already a narrow enough list and
assigning yourself an issue is a habit far fewer repositories have than Linear
workspaces do.

**An empty answer is a sentence, never a closed menu.** This is the opposite
reading to the `/` picker's, and the difference is that this menu never opened:
a tracker with nothing to list was indistinguishable from `#` being broken, and
it took the tracker chips with it — the one control that reaches the tracker
that *does* have issues.

> No GitHub repository here.
> No open issues in this repository.
> Nothing assigned to you.
> No issue matches that.

Three different facts and four sentences, because collapsing them would leave
the reader unable to tell a repository this app cannot find from one that simply
has no open issues: the first is fixed by switching tracker, the second by
nothing at all. Withheld while a read is still out, where the placeholder rows
already say the list is coming.

**The row's date is when the issue was filed**, not when it last moved.
"Updated" is a fact about the conversation rather than about the work, and
anything automated touching an issue says more about the bots than about it.
The opened issue's own header still reports the last move, which is where that
question is actually asked.

**And the list is ordered by it, newest first**, or the column would be a date
in no order at all. GitHub's is exactly that, flat. Linear's still groups by
state and ranks by priority inside a group — that is what the headings are for —
so there the dates run in order *within* a group rather than down the page.

**A row says whether anybody has started**, both trackers: a pull-request
glyph and the number, or a count where there are several.

> #143
> 2 PRs

It is the one thing on the row that is not about the issue but about the work,
and it is what the reader scanning a list is looking for — on Linear especially,
where the status glyph says In Progress whether a PR exists or not. Inert, like
the labels and the project chip beside it: a single number could open that PR
and a count could not, and a chip that is a link on some rows and text on others
is worse than one that is never a link. ⌘-click on the row still leaves for the
tracker, where they are listed.

The two trackers answer it differently and both answers are narrow on purpose.
GitHub's is `closedByPullRequestsReferences` — what its own sidebar calls
Development, the PRs that would close the issue — rather than every PR that
happens to mention it. Linear's is the issue's attachments, filtered to
`github.com/<owner>/<repo>/pull/<n>` by **URL** and not by `sourceType`, which
is Linear's own word for where an attachment came from and is a different string
per integration. Enterprise GitHub is not matched, so the cost there is a chip
missing rather than a wrong one.

**No assignee avatar under "Assigned to me".** The answer is the reader on every
row there, so their own face down the edge of a list they asked for by name says
only what the lit chip above it already does. The creator beside it is a
different person and stays.

**A GitHub row names who filed it**, avatar and login, after the title. It is
the person field that always has an answer there — an issue is assigned to
nobody far more often than not — and the row has the width for it, having given
up the priority slot and the status glyph. A Linear row keeps both of those and
an assignee besides, so it says nothing about the creator.

**A GitHub row carries no status glyph.** Linear's six states make it a reading
as well as a control — which of the six this row is on — where GitHub has two
and the switch above has already picked one, so every glyph in the list said the
same word the control at the top of it did. Closing an issue moves to the
Details pane, which carries the same menu.

**Rows name the number alone under GitHub** — `#121`, not
`monorepo-labs/dray#121`. Every row is in the one repository, so the slug would
spend the narrowest column saying the same thing over and over. The *tag* that
lands in the text keeps it whole, since a prompt has no such context and the
identifier there is an address.

---

## Right panel — Issue tab

Two things open this: a session tagged with issues, and a row picked on the
Issues page. Same panel either way — it describes whatever the main column is
showing. A page pick has no session behind it, so it draws no Remove button.

**Tab label**, over a session

> Issue

**Heading**, over a picked issue — where the tab row would be, since there is
only one thing in the pane and nothing to switch to

> Details

**No issue tagged**, and barely ever seen: the tab is drawn only where a session
has a link, so this is the frame between unlinking the last one and the tab
going

> No issue on this session.

It names no cure, and that is the point. A `#` in the composer is a *mention* —
it reaches the model and draws as a button in the bubble, and records nothing.
Linking is the agent's, through `dray issue link`, so a sentence here telling
the reader to do it by hand would be sending them after work they never had.

The status is drawn as a glyph at the head of each row and **its name appears
nowhere** — the row already says it, and a word under the glyph saying the same
thing was the fact twice. The glyph keeps an `aria-label` so a screen reader
still gets the name.

**Uploads inside the description**, where Linear puts them. Images draw as
images; anything else draws as a card with its name, its size, and a download
glyph that appears under the cursor. While the bytes are on their way, and when
they could not be fetched:

> Loading…
> Unavailable

**While a row is open**

> Reading the issue…
> Could not read this issue.
> No description.

**Failed read**

> Connect a tracker on the Issues page to see this issue.
> Linear no longer accepts the saved key. Connect it again on the Issues page.
> Could not reach Linear.

The first names neither tracker, because this row can be either: a session
carries both kinds of link, and the page is where both are connected.

**A panel row names the number alone too**, `#108` rather than
`monorepo-labs/dray#108`: the slug is most of a narrow panel's width spent on
the half that is the same for every issue in the repository, and the panel draws
one issue at a time.

**Meta line**, under the title and above the labels — who filed it first,
because it is the one that always has an answer. A GitHub issue is assigned to
nobody far more often than not, so a line opening with the assignee opens with a
blank on most rows.

> {maya-k} opened this

**Priority is absent on a GitHub row**, not drawn as "no priority". GitHub has
no priority field at all, so a glyph there would say the work is unprioritized
where the truth is that the tracker never asks — and the menu behind it could
only refuse every pick. The status menu stays: it offers the three GitHub has.

**Row buttons** (hover, and their tooltips)

> Remove {DRA-53}
> Remove {DRA-53} from this session
> Open {DRA-53} in the browser

---

## User message

An issue tag in a sent message is a button. Its tooltip:

> Open {DRA-53} in {linear.app}

The hostname is read off the issue's own URL rather than written here, so a
self-hosted tracker names itself.

---

## Main column header

**While the issues page is up**, where a session would otherwise be named

> Issues

The page fills the column but is not a session and never becomes one, so the
header would otherwise sit at "New session" over a list of issues.

---

## Settings dialog

**What is on the Issues page**, each with whose account it is

> On the Issues page
> <Acme>, as <Maya Kowalski>
> Signed out
> Disconnect
> Cancel / Disconnect

**What can be added**, the first screen's own rows

> Add a tracker

**A plugin's menu**

> Update plugin
> Remove plugin
> Cancel / Remove

Disconnecting GitHub or GitLab takes it off the page and leaves its CLI signed
in. Any other tracker's sign-in is forgotten.

---

## CLI — `dray`

**`dray new --issue <ISSUE>`**

> The issue this work is against, like DRA-53. Repeat for several.

**`dray issue`**

> Tag a session with the issue its work is against.

**`dray issue link` / `dray issue unlink`**

> Tag a session with one or more issues.
> Remove issues from a session. The issues themselves are untouched.

**Its flags**

> The issue's title, so the tag reads as more than an identifier.
> The issue's web address, so the tag becomes a link.

**Refused when they would describe more than one issue**

> --title and --url describe one issue, so name one

**Refused when nothing names a session.** The session is optional so that the
documented call names no environment variable, which Claude Code refuses inside
a worktree. Run from a person's own terminal there is nothing to fall back to,
so the sentence names the cure rather than guessing at a session.

> no session named, and DRAY_SESSION_ID is not set: name the session, as printed by `dray ls`

**Refused when a session is named and no issue is.** The same sentence the app
answers with, so the two cannot drift into two ways of saying one thing.

> name at least one issue, like DRA-53

**A GitHub issue is named the same way**, in GitHub's own cross-repo spelling:

> dray issue link owner/repo#12 --title "…" --url "…"

Never a bare `#12`. A number alone is meaningful only relative to a repository,
and a prompt is full of them — so a tag that linked one would file a session
under whichever repo happened to be nearest, which is a wrong link that reads
exactly like a right one. The shape is also what says which tracker a link
belongs to, since `dray issue link` asks the tracker nothing.

**After a link or unlink**, the session's whole issue list, one per line:

> DRA-53: Add issue tracker integration

**When there are none left**

> No issues on this session.

---

## What a tag looks like, everywhere

One shape, whoever wrote it — picked from the composer's `#` menu, typed by
hand, or appended by the CLI's `--issue`:

> #DRA-53 Add issue tracker integration
> #monorepo-labs/dray#121 Add oh-my-pi as a fourth harness

The title is in the text rather than drawn beside it. That is what lets the
model read it, the transcript paint it, and the composer's overlay stay in
register with the textarea underneath.

The identifier is whatever that tracker calls the issue, and its shape is what
says which tracker it is — a `#` inside it is GitHub's, since a Linear
identifier is a team key and a number and holds none.

---

## A tracker plugin

Every name, field, sentence of help and refusal below in `<angle brackets>` is the
plugin's own. The rest is Dray's.

**The issues page, connected**

> <Jira> no longer accepts the saved sign-in.
> <Jira> isn't connected.
> <Jira> took longer than 20 seconds to answer.
> <Jira> is limiting requests. Try again in <30>s.
> The <Jira> plugin answered nothing Dray reads: <its last words>
> The <Jira> plugin answered issues Dray can't read: <what is wrong>. `dray plugin check` says more.
> The <Jira> plugin didn't start: <why>

**A phone, where nothing can be connected**

> <Jira> refused the saved sign-in. Connect it again on the desktop app.
> <Jira> is not connected.

---

## Filing, commenting and turning a tracker off

What `dray issue` and the screens say when one is refused.

> Give the issue a title.
> The comment is empty.
> Name the team the issue goes to: <Engineering, Design>.
> Name the repository, as owner/repo.
> Name the project, as group/subgroup/project.
> Linear has no team "<X>". It has: <Engineering, Design>.
> Linear has no project or team "<X>".
> Linear has no label "<x>" there.
> <owner/repo> has no label "<x>".
> "<x>" isn't a repository. Write owner/repo.
> "<x>" isn't a GitLab project. Write group/subgroup/project, or host/group/project.
> "<x>" isn't urgent, high, medium, low or none
> Linear issues have no type.
> Linear refused the issue.
> Linear refused the comment.
> The issue was sent, but <GitHub> answered nothing Dray can read back. Look in <GitHub> before trying again.
> GitLab at <host> took longer than <15> seconds to answer.
> Only GitHub and GitLab are turned off here. Disconnect any other tracker.
