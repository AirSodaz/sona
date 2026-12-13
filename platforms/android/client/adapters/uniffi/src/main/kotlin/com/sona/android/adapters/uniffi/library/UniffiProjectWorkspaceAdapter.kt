package com.sona.android.adapters.uniffi.library

import com.sona.android.application.library.ProjectFields
import com.sona.android.application.library.ProjectRecord
import com.sona.android.application.library.ProjectWorkspacePort
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.sona_uniffi_bind.FfiProjectCreateInputV1
import uniffi.sona_uniffi_bind.FfiProjectRecordV1
import uniffi.sona_uniffi_bind.FfiProjectUpdateInputV1
import uniffi.sona_uniffi_bind.createProjectV1
import uniffi.sona_uniffi_bind.deleteProjectV1
import uniffi.sona_uniffi_bind.loadProjectRepositoryV1
import uniffi.sona_uniffi_bind.reorderProjectsV1
import uniffi.sona_uniffi_bind.updateProjectV1

class UniffiProjectWorkspaceAdapter(
    private val appDataDir: String,
    private val onLocalChange: () -> Unit = {},
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
) : ProjectWorkspacePort {
    init { require(appDataDir.isNotBlank()) { "Project app data directory must not be blank." } }

    override suspend fun listProjects(): List<ProjectRecord> = withContext(ioDispatcher) {
        loadProjectRepositoryV1(appDataDir).projects.map(FfiProjectRecordV1::toApplication)
    }

    override suspend fun createProject(request: ProjectFields): ProjectRecord {
        require(request.name.isNotBlank()) { "Project name must not be blank." }
        return withContext(ioDispatcher) {
            createProjectV1(
                appDataDir,
                FfiProjectCreateInputV1(request.name.trim(), request.description, request.icon, request.color),
            ).toApplication()
        }.also { onLocalChange() }
    }

    override suspend fun updateProject(original: ProjectRecord, request: ProjectFields): ProjectRecord? {
        require(original.id.isNotBlank() && request.name.isNotBlank()) { "Project ID and name must not be blank." }
        return withContext(ioDispatcher) {
            updateProjectV1(
                appDataDir,
                original.id,
                request.changesFrom(original),
            )?.toApplication()
        }?.also { onLocalChange() }
    }

    override suspend fun reorderProjects(projectIds: List<String>): List<ProjectRecord> =
        withContext(ioDispatcher) {
            reorderProjectsV1(appDataDir, projectIds).map(FfiProjectRecordV1::toApplication)
        }.also { onLocalChange() }

    override suspend fun deleteProject(projectId: String) {
        require(projectId.isNotBlank()) { "Project ID must not be blank." }
        withContext(ioDispatcher) {
            deleteProjectV1(appDataDir, projectId)
        }
        onLocalChange()
    }
}

// A null field means “leave unchanged” in the shared repository. Preserve desktop-only
// values and concurrent edits; an explicit empty description still clears it.
internal fun ProjectFields.changesFrom(original: ProjectRecord) = FfiProjectUpdateInputV1(
    name = name.trim().takeUnless { it == original.name },
    description = description?.takeUnless { it == original.description },
    icon = icon?.takeUnless { it == original.icon },
    color = color?.takeUnless { it == original.color },
)

internal fun FfiProjectRecordV1.toApplication() = ProjectRecord(
    id, name, description, icon, color,
    sortOrder.toLongChecked("Project sort order"),
    createdAt.toLongChecked("Project created timestamp"),
    updatedAt.toLongChecked("Project updated timestamp"),
)

private fun ULong.toLongChecked(label: String): Long {
    require(this <= Long.MAX_VALUE.toULong()) { "$label exceeds the Android Long range." }
    return toLong()
}
