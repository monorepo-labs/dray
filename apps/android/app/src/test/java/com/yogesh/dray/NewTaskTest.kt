package com.yogesh.dray

import com.yogesh.dray.model.AcpInfo
import com.yogesh.dray.model.AgentAvailability
import com.yogesh.dray.model.Model
import com.yogesh.dray.model.Picks
import com.yogesh.dray.store.AttachPick
import com.yogesh.dray.store.ProjectChoice
import com.yogesh.dray.store.RepoAccess
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NewTaskTest {
    private val models = listOf(Model("fable"), Model("opus"), Model("haiku"))

    @Test fun usableModelKeepsAPickTheListHas() = assertEquals("haiku", Picks.usableModel(models, "haiku", "claude_code"))

    @Test fun usableModelFallsToTheHarnessDefaultNotTheHead() = assertEquals("opus", Picks.usableModel(models, "gone", "claude_code"))

    @Test fun usableModelTakesTheHeadOnlyWithoutTheDefault() =
        assertEquals("fable", Picks.usableModel(listOf(Model("fable"), Model("haiku")), "gone", "claude_code"))

    @Test fun usableModelLeavesAnEmptyDefaultToTheHarness() = assertEquals("", Picks.usableModel(models, "gone", "pi"))

    @Test fun usableModelStandsWhileTheListIsUnread() = assertEquals("gone", Picks.usableModel(emptyList(), "gone", "claude_code"))

    @Test fun projectChoiceNamesTheFolderAboveOnlyWhenSplit() {
        assertEquals("dray", ProjectChoice("dray", null).label)
        assertEquals("dray — work", ProjectChoice("dray", "/home/me/work/dray").label)
    }

    /** `dray draft start` and the desktop read a draft saved on a machine without its project by this exact path. */
    @Test fun attachPickSavesTheDesktopsDraftPath() =
        assertEquals("/:attach/github.com/yogesharc/yogesh", AttachPick("s", "yogesh", "github.com/yogesharc/yogesh", "yogesharc/yogesh").draftPath)

    /** Only an answer that a clone would fail holds Start; an unknown one sends and lets the clone say why. */
    @Test fun onlyAKnownRefusalHoldsStart() {
        assertTrue(RepoAccess.NoCli.blocks)
        assertTrue(RepoAccess.NotAuthenticated.blocks)
        assertTrue(RepoAccess.NoAccess.blocks)
        assertFalse(RepoAccess.Ok.blocks)
        assertFalse(RepoAccess.Unknown.blocks)
    }

    /** The desktop's `acpStances`: an added agent read nowhere yet has Ask and Bypass, and falls to Ask. */
    @Test fun anUnreadAddedAgentHonoursAskAndBypassOnly() {
        assertTrue(Picks.honours("acp:unread", "manual"))
        assertTrue(Picks.honours("acp:unread", "bypassPermissions"))
        assertFalse(Picks.honours("acp:unread", "auto"))
        assertEquals("manual", Picks.stanceFor("acp:unread", "auto"))
        assertFalse(Picks.offersStances("pi"))
    }

    @Test fun anAddedAgentTakesTheStancesItsModesName() {
        Picks.learn(listOf(AgentAvailability("acp:modes", acp = AcpInfo(stances = listOf("manual", "plan", "auto")))))
        assertTrue(Picks.honours("acp:modes", "plan"))
        assertFalse(Picks.honours("acp:modes", "bypassPermissions"))
        assertEquals("auto", Picks.stanceFor("acp:modes", "auto"))
        assertEquals("manual", Picks.stanceFor("acp:modes", "bypassPermissions"))
    }
}
