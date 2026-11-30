package com.yogesh.dray.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/**
 * The phone's Dray account (#1742): signed in, the teams' servers are listed beside the paired ones
 * and connect with no pairing code; signed out, the three ways in the site offers.
 */
@Composable
fun AccountRows() {
    val store = LocalStore.current
    val user = store.account.user
    Column {
        Text(
            "Dray account",
            Modifier.padding(start = 16.dp, bottom = 6.dp),
            style = Dray.Font.footnote.copy(color = Dray.tertiary),
        )
        RowGroup {
            if (user != null) {
                Row(Modifier.padding(start = 16.dp, top = 12.dp, bottom = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Face(user.name, user.image, 28.dp)
                    Column(Modifier.padding(start = 10.dp)) {
                        Text(user.name, style = Dray.Font.body)
                        Text(user.email, style = Dray.Font.footnote.copy(color = Dray.tertiary))
                    }
                }
                RowDivider()
                SettingsRow("Sign out", trailing = false) {
                    store.account.signOut()
                    store.syncTeam()
                }
            } else {
                SettingsRow("Sign in with GitHub", external = true) { store.account.signIn("github") }
                RowDivider()
                SettingsRow("Sign in with Google", external = true) { store.account.signIn("google") }
                RowDivider()
                SettingsRow("Sign in with email", external = true) { store.account.signIn("email") }
            }
        }
        Text(
            if (user != null) "Your teams' servers are listed with your others." else "Sign in to use your team's servers without a pairing code.",
            Modifier.padding(start = 16.dp, top = 6.dp),
            style = Dray.Font.footnote.copy(color = Dray.tertiary),
        )
    }
}
