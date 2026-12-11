package com.yogesh.dray

import com.yogesh.dray.model.BoatBase
import com.yogesh.dray.model.BoatSizes
import com.yogesh.dray.model.clonedProject
import com.yogesh.dray.model.githubSlug
import com.yogesh.dray.model.providerArgs
import com.yogesh.dray.model.tooOldFor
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
            {"repo":"acme/app","status":"ready","setup":{"runtime":"node"},"steps":[],"failedApps":[{"path":"apps/ios","error":"x"}],"auto":null},
            {"repo":"acme/web","status":"building","job":{"kind":"build"}},
            {"repo":"acme/new","status":"setup"}
        ]"""))
        assertEquals(listOf("ready", "building", "setup"), bases.map { it.status })
        assertEquals("apps/ios", bases[0].failedApps.single().path)
        assertEquals(listOf(true, false, false), bases.map { it.rebuildable })
        val sizes = decodeOrNull<BoatSizes>(wireJson.parseToJsonElement(
            """{"sizes":[{"id":"small","name":"Small","vcpu":2,"memoryGb":4}],"picked":"small"}"""))
        assertEquals("2 CPU · 4 GB", sizes?.sizes?.single()?.label)
    }
}
