package com.gorila.gsh.mobile.ui

import android.Manifest
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.appcompat.app.AppCompatDelegate
import androidx.core.os.LocaleListCompat
import com.gorila.gsh.mobile.R

@Composable
fun NotificationsScreen() {
    var enabled by remember { mutableStateOf(Build.VERSION.SDK_INT < 33) }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { enabled = it }
    Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(stringResource(R.string.notifications_title), style = MaterialTheme.typography.headlineSmall)
        Text(stringResource(R.string.notifications_description))
        ElevatedCard(Modifier.fillMaxWidth()) { Text(stringResource(R.string.notification_channel), Modifier.padding(16.dp)) }
        Button(onClick = { if (Build.VERSION.SDK_INT >= 33) permission.launch(Manifest.permission.POST_NOTIFICATIONS) else enabled = true }, modifier = Modifier.heightIn(min = 48.dp)) {
            Text(stringResource(if (enabled) R.string.notification_setting else R.string.enable_notifications))
        }
    }
}

@Composable
fun SettingsScreen(vm: GshViewModel, dark: Boolean = true, onThemeChange: (Boolean) -> Unit = {}, onNotifications: () -> Unit = {}) {
    var language by remember { mutableStateOf(0) }
    var fps by remember { mutableFloatStateOf(5f) }
    Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(stringResource(R.string.settings_title), style = MaterialTheme.typography.headlineSmall)
        ElevatedCard(Modifier.fillMaxWidth()) {
            Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 16.dp), horizontalArrangement = Arrangement.SpaceBetween) {
                Text(stringResource(R.string.theme_dark)); Switch(dark, onThemeChange)
            }
        }
        Text(stringResource(R.string.paired_devices), style = MaterialTheme.typography.titleMedium)
        Text(stringResource(R.string.this_device))
        OutlinedButton(onClick = { vm.unpair("this-device") }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) { Text(stringResource(R.string.revoke_device)) }
        Text(stringResource(R.string.frame_pacing), style = MaterialTheme.typography.titleMedium)
        Slider(fps, { fps = it }, valueRange = 1f..20f)
        Text(stringResource(R.string.notifications_title))
        OutlinedButton(onClick = onNotifications, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) { Text(stringResource(R.string.notification_setting)) }
        Text(stringResource(R.string.language), style = MaterialTheme.typography.titleMedium)
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                FilterChip(selected = language == 0, onClick = { language = 0; AppCompatDelegate.setApplicationLocales(LocaleListCompat.getEmptyLocaleList()) }, label = { Text(stringResource(R.string.language_system)) })
                FilterChip(selected = language == 1, onClick = { language = 1; AppCompatDelegate.setApplicationLocales(LocaleListCompat.forLanguageTags("en")) }, label = { Text(stringResource(R.string.language_english)) })
            }
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                FilterChip(selected = language == 2, onClick = { language = 2; AppCompatDelegate.setApplicationLocales(LocaleListCompat.forLanguageTags("pt-BR")) }, label = { Text(stringResource(R.string.language_portuguese)) })
                FilterChip(selected = language == 3, onClick = { language = 3; AppCompatDelegate.setApplicationLocales(LocaleListCompat.forLanguageTags("es")) }, label = { Text(stringResource(R.string.language_spanish)) })
            }
        }
    }
}
