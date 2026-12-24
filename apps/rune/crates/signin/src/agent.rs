use ui_base::dray_core::harness::Harness;

/// The sign-ins a machine offers, each the agent's own login (`lib/cloudBots.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SignInAgent {
    Claude,
    Codex,
    /// GitHub's CLI, which is no agent.
    Gh,
    Grok,
    Fx,
    Pi,
    Omp,
    OpenCode,
    Antigravity,
}

impl SignInAgent {
    /// How `agent_login_start` spells it.
    pub fn wire_name(self) -> &'static str {
        match self {
            SignInAgent::Claude => "claude",
            SignInAgent::Codex => "codex",
            SignInAgent::Gh => "gh",
            SignInAgent::Grok => "grok",
            SignInAgent::Fx => "fx",
            SignInAgent::Pi => "pi",
            SignInAgent::Omp => "omp",
            SignInAgent::OpenCode => "opencode",
            SignInAgent::Antigravity => "antigravity",
        }
    }

    /// The agent it signs in, `gh` being none.
    pub fn harness(self) -> Option<Harness> {
        Some(match self {
            SignInAgent::Claude => Harness::ClaudeCode,
            SignInAgent::Codex => Harness::Codex,
            SignInAgent::Gh => return None,
            SignInAgent::Grok => Harness::Grok,
            SignInAgent::Fx => Harness::Fx,
            SignInAgent::Pi => Harness::Pi,
            SignInAgent::Omp => Harness::Omp,
            SignInAgent::OpenCode => Harness::OpenCode,
            SignInAgent::Antigravity => Harness::Antigravity,
        })
    }

    /// The sign-in `harness` goes through. None for one added over ACP.
    pub fn of(harness: Harness) -> Option<SignInAgent> {
        Some(match harness {
            Harness::ClaudeCode => SignInAgent::Claude,
            Harness::Codex => SignInAgent::Codex,
            Harness::Grok => SignInAgent::Grok,
            Harness::Fx => SignInAgent::Fx,
            Harness::Pi => SignInAgent::Pi,
            Harness::Omp => SignInAgent::Omp,
            Harness::OpenCode => SignInAgent::OpenCode,
            Harness::Antigravity => SignInAgent::Antigravity,
            Harness::Acp(_) | Harness::Other(_) => return None,
        })
    }

    /// Its name, as the agent picker has it.
    pub fn label(self) -> &'static str {
        self.harness().map_or("GitHub", Harness::label)
    }

    /// Whether its page gives back a code to paste. The rest take a code there.
    pub fn pastes(self) -> bool {
        matches!(self, SignInAgent::Claude | SignInAgent::Antigravity)
    }
}
