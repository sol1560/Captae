package app.captae.app.ui.login

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import app.captae.app.R
import app.captae.app.core.CaptaeRuntime
import app.captae.app.ui.parts.SiteMark
import app.captae.app.ui.parts.str
import app.captae.app.ui.settings.SettingsPage
import app.captae.glass.R as GlassR
import app.captae.glass.controls.GroupedDivider
import app.captae.glass.controls.GroupedMetrics
import app.captae.glass.controls.GroupedSection
import app.captae.glass.controls.SecondaryButton
import app.captae.glass.overlay.DialogAction
import app.captae.glass.overlay.confirmationDialog
import app.captae.glass.theme.CaptaeType
import app.captae.glass.theme.Palette
import app.captae.glass.theme.Text
import kotlinx.coroutines.launch
import uniffi.captae_mobile.LoginSite
import uniffi.captae_mobile.MobileException

/** 设置 › 已登录的网站：常见的都列，别的登录过、验证过的才列 */
@Composable
fun LoginSitesScreen(onBack: () -> Unit, onLogin: (key: String) -> Unit, onFailed: (String) -> Unit) {
  val scope = rememberCoroutineScope()
  val revision by CaptaeRuntime.loginRevision.collectAsState()
  var sites by remember { mutableStateOf<List<LoginSite>>(emptyList()) }
  var leaving by remember { mutableStateOf<String?>(null) }
  LaunchedEffect(revision) { sites = CaptaeRuntime.loginSites() }
  SettingsPage(str(R.string.set_logins), onBack) {
    GroupedSection(footer = str(R.string.set_logins_footer)) {
      sites.forEachIndexed { i, site ->
        if (i > 0) GroupedDivider(GroupedMetrics.rowPadding + 30.dp)
        Row(
          Modifier.fillMaxWidth().heightIn(min = GroupedMetrics.rowHeight).padding(horizontal = GroupedMetrics.rowPadding, vertical = 10.dp),
          verticalAlignment = Alignment.CenterVertically,
          horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
          SiteMark(site.key, size = 18.dp, tint = Palette.ink)
          Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(site.name, style = CaptaeType.body, color = Palette.ink)
            if (site.note.isNotEmpty()) Text(site.note, style = CaptaeType.footnote, color = Palette.ink3)
          }
          if (site.state == "out") SecondaryButton(str(R.string.login_sign_in), onClick = { onLogin(site.key) }, compact = true)
          else SecondaryButton(
            str(R.string.login_sign_out), onClick = { leaving = site.key }, compact = true,
            modifier = Modifier.confirmationDialog(
              isPresented = leaving == site.key, onDismiss = { leaving = null }, title = str(R.string.login_sign_out_ask, site.name),
              actions = listOf(
                DialogAction(str(R.string.login_sign_out), DialogAction.Role.Destructive) {
                  scope.launch { try { CaptaeRuntime.logout(site.key) } catch (e: MobileException.Failed) { onFailed(e.detail.message) } }
                },
                DialogAction(str(GlassR.string.glass_cancel), DialogAction.Role.Cancel),
              ),
            ),
          )
        }
      }
    }
  }
}
