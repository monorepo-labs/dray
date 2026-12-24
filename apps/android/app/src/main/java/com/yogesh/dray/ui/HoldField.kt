package com.yogesh.dray.ui

import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation

/**
 * A one-line field that takes no typing while `busy` and keeps its focus and the keyboard all the
 * same. `enabled` drops both, and `readOnly` puts the keyboard away.
 */
@Composable
internal fun HoldField(
    value: String,
    change: (String) -> Unit,
    modifier: Modifier,
    busy: Boolean,
    textStyle: TextStyle,
    visualTransformation: VisualTransformation,
    keyboardOptions: KeyboardOptions,
    keyboardActions: KeyboardActions,
    enabled: Boolean = true,
) {
    // Not the String overload: it remembers text turned down here, then drops the same key pressed again.
    var field by remember { mutableStateOf(TextFieldValue(value)) }
    BasicTextField(
        if (field.text == value) field else field.copy(text = value),
        {
            if (!busy) {
                val typed = it.text != field.text || it.text != value
                field = it
                if (typed) change(it.text)
            }
        },
        modifier,
        enabled = enabled,
        singleLine = true,
        textStyle = textStyle,
        cursorBrush = SolidColor(Dray.text),
        visualTransformation = visualTransformation,
        keyboardOptions = keyboardOptions,
        keyboardActions = keyboardActions,
    )
}

/** Why a try failed. It scrolls itself into view, since the keyboard stays up over the card's foot. */
@Composable
internal fun CardError(message: String, modifier: Modifier = Modifier) {
    val view = remember { BringIntoViewRequester() }
    LaunchedEffect(message) {
        // Laid out first, or it scrolls to the size it was.
        withFrameNanos {}
        view.bringIntoView()
    }
    Text(sentence(message), modifier.bringIntoViewRequester(view), style = Dray.Font.footnote.copy(color = Dray.destructive))
}
