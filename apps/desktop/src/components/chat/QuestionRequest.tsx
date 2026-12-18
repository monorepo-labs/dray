import { useEffect, useMemo, useRef, useState } from "react";

import {
  Questionnaire,
  QuestionnaireActions,
  QuestionnaireChoice,
  QuestionnaireChoiceDescription,
  QuestionnaireChoices,
  QuestionnaireInput,
  QuestionnaireItem,
  QuestionnaireNext,
  QuestionnairePrevious,
  QuestionnaireProgress,
  QuestionnaireSkip,
  QuestionnaireSubmit,
  QuestionnaireTitle,
} from "@/components/ui/questionnaire";
import { useCardKeys } from "@/lib/cardKeys";
import { questionDrafts, type QuestionDraft } from "@/lib/questionDrafts";
import { cn } from "@/lib/utils";
import type { Question } from "@/types/events";

/// The agent asking the reader something, rather than asking to run something.
///
/// Sits where the permission card sits and answers the same way — the harness is
/// blocked on it either way — but it carries no allow or deny. The call is never
/// in question; the filled-in form *is* the answer, and submitting an empty one
/// tells the agent it was ignored.
export default function QuestionRequest({
  requestId,
  questions,
  onAnswer,
  autoFocus = true,
  keyRank,
}: {
  /// What the half-filled form is saved under, so a session switch that
  /// unmounts the card does not take the reader's picks with it.
  requestId: string;
  questions: Question[];
  /// Keyed by each question's verbatim text, because that is the key the
  /// harness matches on. A question the user skipped is absent rather than
  /// empty.
  onAnswer: (answers: Record<string, string>) => void;
  /// Whether the card takes focus on mount. False for a split pane that is
  /// not the focused one — see the effect below.
  autoFocus?: boolean;
  /// Answers number keys and Return pressed outside a text field — see
  /// [useCardKeys]. Undefined takes no keys.
  keyRank?: number;
}) {
  // One-shot, like the permission card: the reply can only be consumed once, so
  // a second submit during the round trip has nothing to answer.
  const [sent, setSent] = useState(false);
  const formRef = useRef<HTMLFormElement>(null);

  // The form answers its own keys once focus is inside it, so a key pressed
  // elsewhere is handed in on the active item's choice: the primitive then
  // picks, steps or submits exactly as it would for a key pressed there.
  const { owns, contested } = useCardKeys(formRef, sent ? undefined : keyRank, (e) => {
    const item = formRef.current?.querySelector("[data-slot=questionnaire-item][data-active]");
    const choice =
      item?.querySelector<HTMLInputElement>("[data-slot=questionnaire-choice] input:checked") ??
      item?.querySelector<HTMLInputElement>("[data-slot=questionnaire-choice] input");
    if (!choice) return false;
    choice.focus();
    choice.dispatchEvent(new KeyboardEvent("keydown", { key: e.key, bubbles: true, cancelable: true }));
    return true;
  });

  // Read once: after mount the form owns its state and the store only follows.
  const [saved] = useState(() => questionDrafts.get(requestId));
  // The box is controlled where the choices are not: a textarea's
  // `defaultValue` is its text node, which React rewrites on every render, and
  // the questionnaire re-renders on any DOM mutation — so the two loop forever.
  const [text, setText] = useState(() => saved?.text ?? {});

  // Deferred a tick because the primitive settles a pick in its own state —
  // typing into the box unchecks a single-select's choice on the next commit —
  // so the DOM read straight off the event is a step behind.
  const persist = () => {
    setTimeout(() => {
      const form = formRef.current;
      if (form) questionDrafts.set(requestId, readDraft(form, questions));
    });
  };

  // Nothing is required. Skipping is a real answer here — the harness honours a
  // partial set and only reports "did not answer" for an empty one — and
  // `Skip` renders at all only for an optional question.
  //
  // `choices` is what the shortcut numbers are assigned from, in this order, so
  // it has to be here and not only in the markup below.
  const items = useMemo(
    () =>
      questions.map((question) => ({
        name: question.question,
        required: false,
        choices: question.options.map((option) => ({ value: option.label })),
      })),
    [questions],
  );

  // The questionnaire listens on its own form rather than on the window, so
  // nothing is typeable until focus is inside it. Landing on the first choice
  // rather than the form arms every key at once: a number picks, arrows move,
  // and Enter confirms — that last one only fires when the event target is a
  // choice, so focusing the form itself would leave Enter dead.
  //
  // Taking focus is defensible here and nowhere else in the app: the agent is
  // blocked until this is answered, so it is the one thing on screen the reader
  // has to deal with. Once per mount — a re-render must not yank the caret back
  // out of the free-text box.
  //
  // The free-text box is the fallback, and it is not a nicety: pi's `input` and
  // `editor` dialogs carry no choices at all, so a choice-only query found
  // nothing and left focus in the composer. Typing then edited a prompt while
  // the agent sat blocked behind the card, and Enter sent it.
  //
  // Only for the transcript that has the focus: in a split view every pane
  // draws its own cards, and one in a pane the composer is not serving would
  // pull the caret out of the reader's typing.
  // Once, on the first render where it may: a card mounted in an unfocused
  // pane takes the caret when that pane is focused, and never again after.
  const tookFocus = useRef(false);
  useEffect(() => {
    if (!autoFocus || tookFocus.current) return;
    tookFocus.current = true;
    // The active item alone: a restored card can open on a later question, and
    // the hidden ones are inert.
    const form = formRef.current?.querySelector("[data-slot=questionnaire-item][data-active]");
    const target =
      form?.querySelector<HTMLInputElement>(
        "[data-slot=questionnaire-choice] input"
      ) ?? form?.querySelector<HTMLTextAreaElement>("[data-slot=questionnaire-input]");

    target?.focus();
  }, [autoFocus]);

  return (
    // Narrower than the transcript it sits in. Options are a few words each, so
    // a full-width row leaves most of itself empty and puts the click target a
    // long way from the text naming it. No card chrome: the choices carry their
    // own borders, and a box around boxes reads as a third surface.
    // Ringed only while another card is up too, to say which one the keys reach.
    <div className={cn("max-w-md rounded-xl", owns && contested && "outline-2 outline-offset-8 outline-ring/50")}>
      <Questionnaire
        ref={formRef}
        className="gap-3"
        // Numbers rather than letters: an option's label is a word, so a letter
        // badge invites reading it as that word's initial when it isn't.
        shortcuts="numbers"
        items={items}
        defaultItem={saved?.item}
        onItemChange={persist}
        onChange={persist}
        onSubmit={(event) => {
          event.preventDefault();
          if (sent) return;
          setSent(true);
          onAnswer(collectAnswers(new FormData(event.currentTarget), questions));
        }}
      >
        {/* One question needs no "1 of 1". */}
        {questions.length > 1 && <QuestionnaireProgress />}

        {questions.map((question) => (
          <QuestionnaireItem
            // The harness guarantees question texts are unique within a call,
            // which is what lets the text serve as the form field name — and
            // keying the answer map by it needs no second mapping to drift.
            key={question.question}
            name={question.question}
            multiple={question.multiSelect}
            // `max-h-max`: under the transcript's `@container`, WebKit sizes a
            // flex `<fieldset>` with a `<legend>` as if the legend were there
            // twice, leaving a gap the title's height under the choices.
            className="gap-2 max-h-max"
          >
            {/* `header` is deliberately unrendered. It is a chip-sized label the
                model writes alongside the question — "Indentation" over "Tabs or
                spaces?" — which reads as a heading for a section that isn't
                there, and says nothing the question doesn't. Anything a reader
                must see belongs in the question text; `pi/dialog.rs` puts a
                dialog's title there for exactly that reason.

                `whitespace-pre-line` because that text can be two sentences: a
                pi `confirm` carries a short question and the detail under it,
                and run together on one line the detail reads as part of the
                question. */}
            <QuestionnaireTitle className="text-chat font-medium whitespace-pre-line">
              {question.question}
            </QuestionnaireTitle>

            <QuestionnaireChoices>
              {question.options.map((option) => (
                // The label is the value: the harness has no option ids, and
                // the answer it matches is the label string itself.
                // `min-h-0` drops the component's 44px touch target: this is a
                // desktop app, and an 11-unit floor on a one-word option is most
                // of the row's height doing nothing.
                <QuestionnaireChoice
                  key={option.label}
                  value={option.label}
                  defaultChecked={saved?.picked[question.question]?.includes(option.label)}
                  className="min-h-0 py-2"
                >
                  <span className="font-medium">{option.label}</span>
                  {option.description && (
                    <QuestionnaireChoiceDescription>
                      {option.description}
                    </QuestionnaireChoiceDescription>
                  )}
                  {option.preview && (
                    <pre className="mt-1.5 overflow-x-auto rounded-md border border-border px-2.5 py-2 font-mono text-xs">
                      {option.preview}
                    </pre>
                  )}
                </QuestionnaireChoice>
              ))}

              {/* Offered wherever the asker can take an answer that isn't on
                  the list, which is every `AskUserQuestion`: the harness
                  promises the user a box and tells the model not to add an
                  "Other" option because of it, so dropping it there removes an
                  answer the question was written to allow.

                  pi's extension dialogs are the exception and the flag is
                  theirs. A `select` resolves to one of the extension's own
                  labels and a `confirm` to a boolean, so a typed sentence is
                  not an answer either can be given — the extension would be
                  handed a string it has no branch for. */}
              {question.freeText && (
                <QuestionnaireInput
                  // A typed answer is prose and can run to a sentence or two, so
                  // the box grows down instead of scrolling one line sideways —
                  // an answer the reader cannot see all of is one they cannot
                  // check before sending. `field-sizing: content` does the
                  // growing natively; the cap stops a pasted essay pushing Send
                  // off the bottom of the transcript.
                  render={<textarea rows={1} />}
                  aria-label="Another answer"
                  placeholder="Something else…"
                  value={text[question.question] ?? ""}
                  onChange={(event) =>
                    setText((prev) => ({ ...prev, [question.question]: event.target.value }))
                  }
                  // `sm:min-h-10` as well as `min-h-10`: the component's own
                  // base drops its touch-target floor to zero above `sm`, which
                  // is every window this app runs in.
                  className="field-sizing-content h-auto max-h-40 min-h-10 resize-none py-2 sm:min-h-10"
                  onKeyDown={(event) => {
                    // Enter answers the card — the questionnaire's own handler
                    // sits on the form above and takes it whatever the target —
                    // so a newline needs the other chord, and stopping the
                    // bubble is the only way to leave it to the textarea.
                    if (event.key === "Enter" && event.shiftKey) event.stopPropagation();
                  }}
                />
              )}
            </QuestionnaireChoices>
          </QuestionnaireItem>
        ))}

        {/* A flex row rather than the component's three-column grid. Only ever
            two of these four are visible — Previous and Next hide for a single
            question, Next and Send are mutually exclusive — so the grid is a
            fixed set of tracks holding mostly hidden, `inert` cells, and its
            height comes from the tracks rather than from the buttons in it.
            A row is sized by what is actually in it, which is the property that
            matters here.

            `min-h-0` throughout drops the component's 44px touch targets: those
            are a mobile floor, and on a one-word option or a "Skip" they are
            most of the height doing nothing. */}
        <QuestionnaireActions className="flex min-h-0 items-center gap-2 sm:min-h-0">
          {/* Skip and the forward button split the row 20/80, so the answer is
              the bigger target. Previous keeps its own width. */}
          <QuestionnairePrevious size="sm" disabled={sent} className="h-8 min-h-0" />
          <QuestionnaireSkip size="sm" disabled={sent} onClick={persist} className="h-8 min-h-0 flex-1" />
          <QuestionnaireNext size="sm" disabled={sent} className="h-8 min-h-0 flex-4" />
          <QuestionnaireSubmit size="sm" disabled={sent} className="h-8 min-h-0 flex-4">
            Send
          </QuestionnaireSubmit>
        </QuestionnaireActions>
      </Questionnaire>
    </div>
  );
}

/// The form as the reader left it, for the card to reopen on.
///
/// A single-select's text is kept only while no choice is picked: the box is
/// then the answer, and restoring both would hand the answer to whichever the
/// questionnaire registers last.
function readDraft(form: HTMLFormElement, questions: Question[]): QuestionDraft {
  const draft: QuestionDraft = { picked: {}, text: {} };
  const items = form.querySelectorAll("[data-slot=questionnaire-item]");

  questions.forEach((question, index) => {
    const item = items[index];
    if (!item) return;
    if (item.hasAttribute("data-active")) draft.item = question.question;

    const picked = Array.from(
      item.querySelectorAll<HTMLInputElement>("[data-slot=questionnaire-choice-input]:checked"),
      (input) => input.value,
    );
    draft.picked[question.question] = picked;
    const box = item.querySelector<HTMLTextAreaElement>("[data-slot=questionnaire-input]");
    if (box?.value && (question.multiSelect || picked.length === 0)) {
      draft.text[question.question] = box.value;
    }
  });

  return draft;
}

/// Reads the form back in the questions' own order.
///
/// `getAll` because a multi-select item puts one entry per checked box on the
/// form, while the harness wants a single comma-separated string — the same
/// shape its own dialog sends. A question with nothing checked and nothing typed
/// is left out entirely, which is what "skipped" means on the wire.
function collectAnswers(data: FormData, questions: Question[]): Record<string, string> {
  const answers: Record<string, string> = {};

  for (const question of questions) {
    const picked = data
      .getAll(question.question)
      .map(String)
      .filter((value) => value.trim().length > 0);

    if (picked.length > 0) answers[question.question] = picked.join(", ");
  }

  return answers;
}
