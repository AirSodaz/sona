package com.sona.android.app.feature.settings

import android.content.pm.PackageManager
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AppLauncherIconControllerTest {

    private data class ComponentCall(
        val component: LauncherAliasComponent,
        val state: Int,
        val flags: Int,
    )

    @Test
    fun `current defaults to light when dark alias is not explicitly enabled`() {
        val states = mutableMapOf<LauncherAliasComponent, Int>()

        val resolved = AppLauncherIconController.current(
            packageName = "com.sona.android",
            getComponentState = { states[it] ?: PackageManager.COMPONENT_ENABLED_STATE_DEFAULT },
        )

        assertEquals(AppLauncherIcon.LIGHT, resolved)
    }

    @Test
    fun `current returns dark when dark alias is explicitly enabled`() {
        val dark = LauncherAliasComponent("com.sona.android.nightly", AppLauncherIconController.DARK_ALIAS_CLASS)
        val states = mapOf(dark to PackageManager.COMPONENT_ENABLED_STATE_ENABLED)

        val resolved = AppLauncherIconController.current(
            packageName = "com.sona.android.nightly",
            getComponentState = { states[it] ?: PackageManager.COMPONENT_ENABLED_STATE_DEFAULT },
        )

        assertEquals(AppLauncherIcon.DARK, resolved)
    }

    @Test
    fun `apply enables target alias before disabling previous alias using namespace class names`() {
        val packageName = "com.sona.android.nightly"
        val states = mutableMapOf(
            LauncherAliasComponent(packageName, AppLauncherIconController.LIGHT_ALIAS_CLASS) to
                PackageManager.COMPONENT_ENABLED_STATE_DEFAULT,
            LauncherAliasComponent(packageName, AppLauncherIconController.DARK_ALIAS_CLASS) to
                PackageManager.COMPONENT_ENABLED_STATE_DEFAULT,
        )
        val calls = mutableListOf<ComponentCall>()

        AppLauncherIconController.apply(
            packageName = packageName,
            icon = AppLauncherIcon.DARK,
            getComponentState = { states[it] ?: PackageManager.COMPONENT_ENABLED_STATE_DEFAULT },
            setComponentState = { component, state, flags ->
                calls += ComponentCall(component, state, flags)
                states[component] = state
            },
        )

        assertEquals(
            listOf(
                ComponentCall(
                    component = LauncherAliasComponent(packageName, AppLauncherIconController.DARK_ALIAS_CLASS),
                    state = PackageManager.COMPONENT_ENABLED_STATE_ENABLED,
                    flags = PackageManager.DONT_KILL_APP,
                ),
                ComponentCall(
                    component = LauncherAliasComponent(packageName, AppLauncherIconController.LIGHT_ALIAS_CLASS),
                    state = PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                    flags = PackageManager.DONT_KILL_APP,
                ),
            ),
            calls,
        )
    }

    @Test
    fun `apply is idempotent when desired alias is already active and other is disabled`() {
        val packageName = "com.sona.android"
        val states = mapOf(
            LauncherAliasComponent(packageName, AppLauncherIconController.LIGHT_ALIAS_CLASS) to
                PackageManager.COMPONENT_ENABLED_STATE_ENABLED,
            LauncherAliasComponent(packageName, AppLauncherIconController.DARK_ALIAS_CLASS) to
                PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
        )
        val calls = mutableListOf<ComponentCall>()

        AppLauncherIconController.apply(
            packageName = packageName,
            icon = AppLauncherIcon.LIGHT,
            getComponentState = { states[it] ?: PackageManager.COMPONENT_ENABLED_STATE_DEFAULT },
            setComponentState = { component, state, flags ->
                calls += ComponentCall(component, state, flags)
            },
        )

        assertTrue(calls.isEmpty())
    }
}
