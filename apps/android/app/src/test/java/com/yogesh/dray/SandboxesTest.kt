package com.yogesh.dray

import com.yogesh.dray.model.AutoRebuild
import com.yogesh.dray.model.BaseApp
import com.yogesh.dray.model.BaseSetup
import com.yogesh.dray.model.BoatAccount
import com.yogesh.dray.model.BoatBase
import com.yogesh.dray.model.SandboxAccount
import com.yogesh.dray.model.accountRank
import com.yogesh.dray.model.isSandboxId
import com.yogesh.dray.model.providerOf
import com.yogesh.dray.model.sandboxLabel
import com.yogesh.dray.model.sandboxNames
import com.yogesh.dray.model.BoatSizes
import com.yogesh.dray.model.DetectedSetup
import com.yogesh.dray.model.EnvEdit
import com.yogesh.dray.model.SignIns
import com.yogesh.dray.model.SignedIn
import com.yogesh.dray.model.autoLabel
import com.yogesh.dray.model.autoToLocal
import com.yogesh.dray.model.autoToUtc
import com.yogesh.dray.model.baseRepos
import com.yogesh.dray.model.basesReady
import com.yogesh.dray.model.clonedProject
import com.yogesh.dray.model.githubSlug
import com.yogesh.dray.model.parseDotenv
import com.yogesh.dray.model.providerArgs
import com.yogesh.dray.model.signedInDetail
import com.yogesh.dray.model.tooOldFor
import com.yogesh.dray.model.withDetected
import java.time.LocalDate
import java.time.ZoneId
import com.yogesh.dray.wire.Project
import com.yogesh.dray.wire.decodeList
import com.yogesh.dray.wire.decodeOrNull
import com.yogesh.dray.wire.wireJson
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SandboxesTest {
    @Test fun slugFromGithubRemotesOnly() {
        assertEquals("acme/app", githubSlug("github.com/acme/app"))
        assertEquals("acme/app", githubSlug("www.github.com/acme/app"))
        assertNull(githubSlug("gitlab.com/acme/app"))
        assertNull(githubSlug("github.com/acme/app/extra"))
        assertNull(githubSlug(null))
    }

    @Test fun boatCallsNameNoProvider() {
        assertEquals(0, providerArgs("boat").size)
        assertEquals(listOf("provider" to "e2b"), providerArgs("e2b").toList())
    }

    @Test fun olderServersOnlyRefuseOtherProviders() {
        assertFalse(tooOldFor("boat", "0.20.0"))
        assertTrue(tooOldFor("e2b", "0.29.3"))
        assertFalse(tooOldFor("e2b", "0.30.0"))
        assertFalse(tooOldFor("e2b", "0.30.0-beta.2"))
        assertFalse(tooOldFor("instabox", "1.0.0"))
        // The Mac app and a dev build name no release.
        assertFalse(tooOldFor("agent37", null))
    }

    @Test fun secondAccountsWantTheReleaseThatListsThem() {
        assertEquals(listOf("provider" to "boat-1a2b3c4d"), providerArgs("boat-1a2b3c4d").toList())
        assertTrue(tooOldFor("boat-1a2b3c4d", "0.30.1"))
        assertFalse(tooOldFor("boat-1a2b3c4d", "0.30.2"))
        assertFalse(tooOldFor("boat-1a2b3c4d", null))
        assertFalse(tooOldFor("e2b", "0.30.1"))
    }

    @Test fun accountIdsNameTheirProvider() {
        assertTrue(isSandboxId("boat"))
        assertTrue(isSandboxId("e2b-0123abcd"))
        assertFalse(isSandboxId("boat-xyz"))
        assertFalse(isSandboxId("daytona"))
        assertEquals("boat", providerOf("boat-1a2b3c4d"))
        assertEquals("agent37", providerOf("agent37"))
        assertTrue(accountRank("boat") < accountRank("boat-1a2b3c4d"))
        assertTrue(accountRank("boat-1a2b3c4d") < accountRank("instabox"))
    }

    @Test fun accountsAreNamedAndNumberedWhereTwoShareAProvider() {
        val all = listOf(
            "boat" to BoatAccount(true, login = "yogesh", org = "Dray"),
            "boat-1a2b3c4d" to BoatAccount(true, login = "yogesh", org = "Dray"),
            "e2b" to BoatAccount(true, login = "me@x.dev"),
            "instabox" to BoatAccount(true),
        )
        assertEquals(mapOf("boat" to "Dray", "boat-1a2b3c4d" to "Dray 2", "e2b" to "me@x.dev", "instabox" to "Instabox"), sandboxNames(all))
        assertEquals("Boat · Dray 2", sandboxLabel("boat-1a2b3c4d", all))
        assertEquals("Boat · Dray", sandboxLabel("boat", all))
        assertEquals("E2B", sandboxLabel("e2b", all))
        assertEquals("Boat", sandboxLabel("boat", all.take(1)))
    }

    @Test fun decodesTheAccountList() {
        val list = decodeList<SandboxAccount>(wireJson.parseToJsonElement("""[
            {"id":"boat","provider":"boat","account":{"connected":true,"login":"yogesh","org":"Dray","error":null}},
            {"id":"boat-1a2b3c4d","provider":"boat","account":{"connected":true,"login":null,"error":"Boat didn't accept that key."}}
        ]"""))
        assertEquals(listOf("boat", "boat-1a2b3c4d"), list.map { it.id })
        assertEquals("Dray", list[0].account.org)
        assertNull(list[1].account.org)
    }

    @Test fun clonedProjectByRemoteThenFolder() {
        val list = listOf(
            Project("/home/u/dray/other", "other", remote = "github.com/acme/other"),
            Project("/home/u/dray/App", "App", remote = "github.com/Acme/App"),
        )
        assertEquals("/home/u/dray/App", clonedProject(list, "acme/app", { it.remote }, { it.path })?.path)
        val bare = listOf(Project("/home/u/dray/app/", "app"))
        assertEquals("/home/u/dray/app/", clonedProject(bare, "acme/app", { it.remote }, { it.path })?.path)
        assertNull(clonedProject(bare, "acme/web", { it.remote }, { it.path }))
    }

    @Test fun decodesBasesAndSizesLeniently() {
        val bases = decodeList<BoatBase>(wireJson.parseToJsonElement("""[
            {"repo":"acme/app","status":"ready","snapshot":"snap_1","setup":{"runtime":"node"},"steps":[],"failedApps":[{"path":"apps/ios","error":"x"}],"auto":null},
            {"repo":"acme/web","status":"building","job":"build","snapshot":"snap_0"},
            {"repo":"acme/new","status":"setup"}
        ]"""))
        assertEquals(listOf("ready", "building", "setup"), bases.map { it.status })
        assertEquals("apps/ios", bases[0].failedApps.single().path)
        assertEquals(listOf(true, false, false), bases.map { it.rebuildable })
        val sizes = decodeOrNull<BoatSizes>(wireJson.parseToJsonElement(
            """{"sizes":[{"id":"small","name":"Small","vcpu":2,"memoryGb":4}],"picked":"small"}"""))
        assertEquals("2 CPU · 4 GB", sizes?.sizes?.single()?.label)
    }

    @Test fun setupKeepsSavedAndFillsTheRestFromTheCheckout() {
        val saved = BaseSetup(runtime = "node 22", apps = listOf(BaseApp("web", "apps/web", true, "pnpm build", "")), env = listOf("TOKEN"))
        val found = DetectedSetup(
            runtime = "node 20", install = "pnpm install",
            apps = listOf(DetectedSetup.DetectedApp("web", "apps/web", "x", "pnpm test"), DetectedSetup.DetectedApp("api", "apps/api", "cargo build")),
            env = listOf("TOKEN", "DB_URL"),
        )
        val (setup, marks) = withDetected(saved, found)
        assertEquals("node 22", setup.runtime)
        assertEquals("pnpm install", setup.install)
        assertEquals(listOf("pnpm build" to "pnpm test", "cargo build" to ""), setup.apps.map { it.build to it.test })
        assertEquals(listOf(EnvEdit("TOKEN", null), EnvEdit("DB_URL", "")), setup.env)
        assertEquals(setOf("install", "apps/web:test", "apps/api:build"), marks)
    }

    @Test fun dotenvLaterLineWinsAndQuotesGo() {
        val vars = parseDotenv("# x\nexport A=1\nB = \"two words\"\n1BAD=x\nA='3'\n")
        assertEquals(listOf(EnvEdit("A", "3"), EnvEdit("B", "two words")), vars)
    }

    @Test fun autoRebuildMovesItsDayAcrossMidnight() {
        val kolkata = ZoneId.of("Asia/Kolkata")
        val today = LocalDate.of(2026, 12, 9)
        // Monday 03:00 in India is Sunday 21:30 UTC.
        val utc = autoToUtc(AutoRebuild("weekly", 0, 180), kolkata, today)
        assertEquals(AutoRebuild("weekly", 6, 21 * 60 + 30), utc)
        assertEquals(AutoRebuild("weekly", 0, 180), autoToLocal(utc, kolkata, today))
        assertEquals("Mon 03:00", autoLabel(AutoRebuild("weekly", 0, 180)))
    }

    @Test fun basesListEachRepoOnceByName() {
        val bases = listOf(BoatBase("acme/app"), BoatBase("acme/other"))
        assertEquals(listOf("Acme/App", "acme/other", "acme/web"), baseRepos(listOf("github.com/Acme/App", null, "github.com/acme/web"), bases))
    }

    @Test fun basesWantGithubAndOneAgent() {
        assertFalse(basesReady(null))
        assertFalse(basesReady(SignIns(github = SignedIn("me"))))
        assertFalse(basesReady(SignIns(claude = SignedIn())))
        assertTrue(basesReady(SignIns(github = SignedIn("me"), pi = SignedIn())))
        assertNull(signedInDetail(null))
        assertEquals("Signed in", signedInDetail(SignedIn()))
    }
}
