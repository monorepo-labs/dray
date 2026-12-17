import { useEffect, useRef, useState } from "react";
import { ChevronDown, GripVertical, Layers2, Pencil, Plus, Trash2, UserRound } from "lucide-react";

import { ConfirmOrKeep } from "@/components/settings/InRowConfirm";
import { Grip, useRowReorder } from "@/components/settings/rowReorder";
import { CardRow, IconTile, Note, Notes, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { FolderIcon, SpacesIcon } from "@/components/DrayIcons";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import ProfileAvatar from "@/components/browser/ProfileAvatar";
import { OWN_PROFILE, setSpaceProfile, useBrowserProfiles, type BrowserProfiles } from "@/lib/browser";
import { serverName, useServers } from "@/lib/servers";
import { displayPath } from "@/lib/space";
import { LOCAL, serverOfPath } from "@/lib/transport";
import type { Project } from "@/types/events";

/// Where spaces are made and projects filed into them.
///
/// Two lists, and the split is what each one is *for*: the spaces list is where
/// a space is made, renamed or removed, and the projects list files a project
/// into one that already exists. Spaces lead, since a project cannot be filed
/// before there is somewhere to file it.
///
/// The projects list draws every attached project whatever space is up, since a
/// list narrowed by the active space would hide exactly the rows somebody opens
/// this to move.
export default function SpacesSettings({
  projects,
  spaces,
  startNaming = false,
  onSetProjectSpace,
  onRemoveProject,
  onCreateSpace,
  onRenameSpace,
  onRemoveSpace,
  onMoveSpace,
  onMoveProject,
}: {
  projects: Project[];
  spaces: string[];
  /// Opens with the new-space field already up. The sidebar's own "New space"
  /// lands here, and it would otherwise leave the reader on a tab to find the
  /// button they just pressed.
  startNaming?: boolean;
  onSetProjectSpace: (path: string, space: string | null) => void;
  onRemoveProject: (path: string) => void;
  onCreateSpace: (name: string) => void;
  onRenameSpace: (from: string, to: string) => void;
  onRemoveSpace: (name: string) => void;
  /// Steps a space one place. Order is the sidebar switcher's, which walks the
  /// list in the order it is drawn here.
  onMoveSpace: (name: string, delta: number) => void;
  /// Moves a project `delta` places. Order is the composer picker's and the
  /// sidebar filter's, a space drawing its own projects in the same relative
  /// order.
  onMoveProject: (path: string, delta: number) => Promise<void> | void;
}) {
  // The space being named — `""` for a new one, an existing name for a rename.
  // One at a time and held here rather than per row, so opening a second closes
  // the first instead of leaving two half-typed names on screen.
  const [naming, setNaming] = useState<string | null>(startNaming ? "" : null);
  useServers();
  // `null` in a build with no browser, which then has no profile to offer.
  const browser = useBrowserProfiles();
  // Which space has been asked about. Removal takes projects out of a space, so
  // it asks first — in the row, since a modal takes the whole window over
  // something that costs one dropdown to put back.
  const [confirming, setConfirming] = useState<string | null>(null);
  // The same question for the other list. Its own state, so asking about a
  // project cannot leave a space's row half-asked behind it.
  const [detaching, setDetaching] = useState<string | null>(null);
  const spaceDrag = useRowReorder(spaces, (name) => name, onMoveSpace);
  const projectDrag = useRowReorder(
    projects,
    (p) => p.path,
    (p, delta) => onMoveProject(p.path, delta),
  );

  const commit = (previous: string, value: string) => {
    const name = value.trim();
    setNaming(null);
    if (!name || name === previous) return;
    if (previous) onRenameSpace(previous, name);
    else onCreateSpace(name);
  };

  return (
    <>
      <SettingsSection
        title="Spaces"
        // On the heading's own row: it acts on the list under it, and a
        // button at the bottom of a list that grows moves every time one is
        // added.
        action={
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              setConfirming(null);
              setNaming("");
            }}
            className="-my-1 pl-2 text-muted-foreground"
          >
            <Plus />
            New space
          </Button>
        }
      >
        <SettingsCard>
          {naming === "" && (
            <div className="p-2">
              <SpaceNameField
                label="New space"
                initial=""
                action="Create"
                onCommit={(value) => commit("", value)}
                onCancel={() => setNaming(null)}
              />
            </div>
          )}
          {spaces.length === 0 && naming === null && (
            <CardRow icon={<IconTile dim><SpacesIcon /></IconTile>} title="No spaces yet" dim />
          )}
          {spaces.length > 0 && (
            <div ref={spaceDrag.list} className="flex flex-col divide-y divide-background">
              {spaceDrag.shown.map((name, i) =>
                naming === name ? (
                  // Still a child of the list, and still moved aside by a drag
                  // passing it, so the rows' measured places stay true.
                  <div key={name} style={spaceDrag.row(i, "").style} className="flex items-center gap-2 p-2">
                    <span className="w-4 shrink-0" />
                    <IconTile><SpacesIcon /></IconTile>
                    <div className="min-w-0 flex-1">
                      <SpaceNameField
                        label={`Rename ${name}`}
                        initial={name}
                        action="Save"
                        onCommit={(value) => commit(name, value)}
                        onCancel={() => setNaming(null)}
                      />
                    </div>
                  </div>
                ) : (
                  <div key={name} {...spaceDrag.row(i, "min-h-12 gap-2 p-2")}>
                    <Grip label={`Reorder ${name}`} onKeyDown={(e) => spaceDrag.onGripKey(e, i)} />
                    <IconTile><SpacesIcon /></IconTile>
                    <span className="min-w-0 flex-1 truncate pl-1 text-ui font-medium">{name}</span>

                    {confirming === name ? (
                      <ConfirmOrKeep
                        confirmLabel={`Remove ${name}`}
                        keepLabel={`Keep ${name}`}
                        onConfirm={() => {
                          setConfirming(null);
                          onRemoveSpace(name);
                        }}
                        onKeep={() => setConfirming(null)}
                      />
                    ) : (
                      <div className="flex shrink-0 items-center gap-0.5">
                        {browser && <SpaceProfile space={name} state={browser} />}
                        {/* Renaming is a button, not the name itself: a label that
                            turns into a field when clicked is a control nothing says
                            is one. */}
                        <Button
                          variant="ghost"
                          size="icon-sm"
                          aria-label={`Rename ${name}`}
                          onClick={() => {
                            setConfirming(null);
                            setNaming(name);
                          }}
                          className="text-muted-foreground hover:text-foreground"
                        >
                          <Pencil className="size-3.5" />
                        </Button>
                        <Button
                          variant="ghost"
                          size="icon-sm"
                          aria-label={`Remove ${name}`}
                          onClick={() => setConfirming(name)}
                          className="text-muted-foreground hover:text-foreground"
                        >
                          <Trash2 className="size-3.5" />
                        </Button>
                      </div>
                    )}
                  </div>
                ),
              )}
            </div>
          )}
        </SettingsCard>
      </SettingsSection>

      <SettingsSection title="Projects">
        <SettingsCard>
          {projects.length === 0 ? (
            <CardRow
              icon={<IconTile dim><FolderIcon /></IconTile>}
              title="No projects attached yet"
              detail="Attach one from the composer, then file it into a space here."
              dim
            />
          ) : (
            <div ref={projectDrag.list} className="flex flex-col divide-y divide-background">
              {projectDrag.shown.map((project, i) => (
                <div key={project.path} {...projectDrag.row(i, "min-h-12 gap-2 p-2")}>
                  <Grip label={`Reorder ${project.name}`} onKeyDown={(e) => projectDrag.onGripKey(e, i)} />
                  <IconTile><FolderIcon /></IconTile>
                  <div className="flex min-w-0 flex-1 flex-col gap-0.5 pl-1">
                    <span className="truncate text-ui font-medium">{project.name}</span>
                    {/* Two projects can share a folder name, so the path is drawn
                        rather than hovered for. */}
                    <span className="truncate text-xs text-muted-foreground">
                      {serverOfPath(project.path) !== LOCAL && `${serverName(serverOfPath(project.path))} · `}
                      {displayPath(project.path)}
                    </span>
                  </div>

                  {/* The question takes the row's controls over, picker included:
                      offering to file a project into a space while asking whether
                      to keep the project at all is two answers wanted at once. */}
                  {detaching === project.path ? (
                    <ConfirmOrKeep
                      confirmLabel={`Remove ${project.name}`}
                      keepLabel={`Keep ${project.name}`}
                      onConfirm={() => {
                        setDetaching(null);
                        onRemoveProject(project.path);
                      }}
                      onKeep={() => setDetaching(null)}
                    />
                  ) : (
                    <div className="flex shrink-0 items-center gap-0.5">
                      <DropdownMenu>
                        <DropdownMenuTrigger asChild>
                          <Button
                            variant="ghost"
                            size="sm"
                            // Hugs its label: a fixed width holds a column of air
                            // open beside "No space" to fit a name nobody has
                            // typed yet.
                            className="max-w-40 shrink-0 gap-1 px-2 text-ui text-muted-foreground"
                          >
                            <span className="truncate">{project.space ?? "No space"}</span>
                            <ChevronDown className="size-3 shrink-0 opacity-60" />
                          </Button>
                        </DropdownMenuTrigger>

                        <DropdownMenuContent align="end">
                          <DropdownMenuRadioGroup
                            // No space rides on the empty string, which no space
                            // can be named — the same bargain the sidebar's
                            // switcher makes.
                            value={project.space ?? ""}
                            onValueChange={(next) => onSetProjectSpace(project.path, next === "" ? null : next)}
                          >
                            <DropdownMenuRadioItem value="" className="text-ui">
                              No space
                            </DropdownMenuRadioItem>
                            {spaces.map((name) => (
                              <DropdownMenuRadioItem key={name} value={name} className="text-ui">
                                <span className="truncate">{name}</span>
                              </DropdownMenuRadioItem>
                            ))}
                          </DropdownMenuRadioGroup>
                        </DropdownMenuContent>
                      </DropdownMenu>

                      <Button
                        variant="ghost"
                        size="icon-sm"
                        aria-label={`Remove ${project.name}`}
                        onClick={() => setDetaching(project.path)}
                        className="text-muted-foreground hover:text-foreground"
                      >
                        <Trash2 className="size-3.5" />
                      </Button>
                    </div>
                  )}
                </div>
              ))}
            </div>
          )}
        </SettingsCard>
      </SettingsSection>

      <Notes>
        <Note icon={<Layers2 />}>A space shows only its projects. The rest keep running, out of sight</Note>
        <Note icon={<GripVertical />}>Drag to reorder. The switcher, composer and sidebar follow this order</Note>
        {browser && (
          <Note icon={<UserRound />}>
            A space's browser profile is where its tasks open pages, unless a task picks another
          </Note>
        )}
      </Notes>
    </>
  );
}

/// The browser profile a space's tasks open in when they picked none. No
/// profile rides on the empty string, as No space does above, and follows
/// Settings › Browser.
function SpaceProfile({ space, state }: { space: string; state: BrowserProfiles }) {
  const picked = state.spaces[space] ?? "";
  const known = picked === OWN_PROFILE || state.profiles.some((p) => p.id === picked);
  const value = known ? picked : "";
  const label =
    value === "" ? "Browser setting" : value === OWN_PROFILE ? "One per task" : state.profiles.find((p) => p.id === value)?.name;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="ghost"
          size="sm"
          aria-label={`Browser profile for ${space}`}
          className="max-w-40 shrink-0 gap-1 px-2 text-ui text-muted-foreground"
        >
          {value === "" ? <UserRound className="size-3.5 shrink-0" /> : <ProfileAvatar id={value} size={14} className="size-3.5" />}
          <span className="truncate">{label}</span>
          <ChevronDown className="size-3 shrink-0 opacity-60" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-auto min-w-40 max-w-64">
        <DropdownMenuRadioGroup
          value={value}
          onValueChange={(next) => void setSpaceProfile(space, next === "" ? null : next).catch(console.error)}
        >
          <DropdownMenuRadioItem value="" className="text-ui">
            Browser setting
          </DropdownMenuRadioItem>
          {state.profiles.map((p) => (
            <DropdownMenuRadioItem key={p.id} value={p.id} className="text-ui">
              <ProfileAvatar id={p.id} size={14} className="size-3.5" />
              <span className="truncate">{p.name}</span>
            </DropdownMenuRadioItem>
          ))}
          <DropdownMenuRadioItem value={OWN_PROFILE} className="text-ui">
            <ProfileAvatar id={OWN_PROFILE} size={14} className="size-3.5" />
            One per task
          </DropdownMenuRadioItem>
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/// The one field a space is named in, new or renamed — and a server, renamed.
///
/// Full width, with its two answers under it. Nothing else ends it: Enter and
/// the button commit, Escape and Cancel drop it, and **losing focus does
/// neither** — reaching for anything else on the tab mid-name would otherwise
/// throw the name away without saying so.
export function SpaceNameField({
  label,
  initial,
  action,
  placeholder = "Space name",
  allowEmpty = false,
  beside,
  onCommit,
  onCancel,
}: {
  label: string;
  initial: string;
  action: string;
  placeholder?: string;
  /// For a name with a default behind it, where empty means "use that".
  allowEmpty?: boolean;
  /// Drawn between the field and its answers: a choice made with the name.
  beside?: React.ReactNode;
  onCommit: (value: string) => void;
  onCancel: () => void;
}) {
  const [value, setValue] = useState(initial);
  const field = useRef<HTMLInputElement>(null);

  // `autoFocus` alone loses the race when the field arrives *with* the dialog:
  // Radix's focus scope focuses the dialog on open and the menu that opened it
  // hands focus back to its own trigger on close, both after this mounts. A
  // frame later both have finished and the caret can stay put.
  useEffect(() => {
    const frame = requestAnimationFrame(() => field.current?.focus());
    return () => cancelAnimationFrame(frame);
  }, []);

  return (
    // One row: the field takes what the two answers leave, which is the shape
    // every other row on this tab already has.
    <div className="flex items-center gap-2">
      {/* The app's own field, not a hand-rolled one: height, fill and the focus
          ring are all it, so this cannot drift from every other input. */}
      <Input
        ref={field}
        autoFocus
        aria-label={label}
        placeholder={placeholder}
        value={value}
        onChange={(e) => setValue(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            onCancel();
            return;
          }
          if (e.key !== "Enter") return;
          e.preventDefault();
          onCommit(value);
        }}
        className="flex-1 text-ui"
      />
      {beside}
      {/* Default size, which is the field's own height — `sm` beside it left
          the two answers sitting a pixel proud of the box they answer for. */}
      <Button variant="ghost" onClick={onCancel} className="text-ui">
        Cancel
      </Button>
      {/* Disabled on an empty name rather than accepting one and dropping it,
          which reads as the button doing nothing. */}
      <Button disabled={!allowEmpty && !value.trim()} onClick={() => onCommit(value)} className="text-ui">
        {action}
      </Button>
    </div>
  );
}
