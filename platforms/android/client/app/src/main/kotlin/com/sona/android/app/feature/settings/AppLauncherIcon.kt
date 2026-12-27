package com.sona.android.app.feature.settings

import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import androidx.annotation.StringRes
import com.sona.android.app.R

internal enum class AppLauncherIcon(
    val aliasClassName: String,
    @param:StringRes val labelRes: Int,
) {
    LIGHT(
        aliasClassName = AppLauncherIconController.LIGHT_ALIAS_CLASS,
        labelRes = R.string.appearance_launcher_icon_light,
    ),
    DARK(
        aliasClassName = AppLauncherIconController.DARK_ALIAS_CLASS,
        labelRes = R.string.appearance_launcher_icon_dark,
    ),
}

internal data class LauncherAliasComponent(
    val packageName: String,
    val className: String,
)

internal object AppLauncherIconController {
    // Must stay pinned to the Android namespace (com.sona.android.app), not applicationId,
    // so both stable (com.sona.android) and nightly (com.sona.android.nightly) resolve correctly.
    const val LIGHT_ALIAS_CLASS = "com.sona.android.app.MainActivityLight"
    const val DARK_ALIAS_CLASS = "com.sona.android.app.MainActivityDark"

    fun current(context: Context): AppLauncherIcon {
        val pm = context.packageManager
        return current(
            packageName = context.packageName,
            getComponentState = { target ->
                pm.getComponentEnabledSetting(ComponentName(target.packageName, target.className))
            },
        )
    }

    fun apply(context: Context, icon: AppLauncherIcon) {
        val pm = context.packageManager
        apply(
            packageName = context.packageName,
            icon = icon,
            getComponentState = { target ->
                pm.getComponentEnabledSetting(ComponentName(target.packageName, target.className))
            },
            setComponentState = { target, state, flags ->
                pm.setComponentEnabledSetting(
                    ComponentName(target.packageName, target.className),
                    state,
                    flags,
                )
            },
        )
    }

    internal fun current(
        packageName: String,
        getComponentState: (LauncherAliasComponent) -> Int,
    ): AppLauncherIcon {
        val darkComponent = LauncherAliasComponent(packageName, DARK_ALIAS_CLASS)
        return if (getComponentState(darkComponent) == PackageManager.COMPONENT_ENABLED_STATE_ENABLED) {
            AppLauncherIcon.DARK
        } else {
            AppLauncherIcon.LIGHT
        }
    }

    internal fun apply(
        packageName: String,
        icon: AppLauncherIcon,
        getComponentState: (LauncherAliasComponent) -> Int,
        setComponentState: (LauncherAliasComponent, Int, Int) -> Unit,
    ) {
        val targetComponent = LauncherAliasComponent(packageName, icon.aliasClassName)
        val otherIcon = if (icon == AppLauncherIcon.DARK) AppLauncherIcon.LIGHT else AppLauncherIcon.DARK
        val otherComponent = LauncherAliasComponent(packageName, otherIcon.aliasClassName)

        // Enable the target alias before disabling the previous one so the launcher never sees zero entries.
        if (getComponentState(targetComponent) != PackageManager.COMPONENT_ENABLED_STATE_ENABLED) {
            setComponentState(
                targetComponent,
                PackageManager.COMPONENT_ENABLED_STATE_ENABLED,
                PackageManager.DONT_KILL_APP,
            )
        }
        if (getComponentState(otherComponent) != PackageManager.COMPONENT_ENABLED_STATE_DISABLED) {
            setComponentState(
                otherComponent,
                PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                PackageManager.DONT_KILL_APP,
            )
        }
    }
}
