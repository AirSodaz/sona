package com.sona.android.application.library

data class ProjectRecord(
    val id: String,
    val name: String,
    val description: String,
    val icon: String,
    val color: String,
    val sortOrder: Long,
    val createdAtEpochMillis: Long,
    val updatedAtEpochMillis: Long,
)

data class ProjectFields(
    val name: String,
    val description: String? = null,
    val icon: String? = null,
    val color: String? = null,
)

interface ProjectWorkspacePort {
    suspend fun listProjects(): List<ProjectRecord>
    suspend fun createProject(request: ProjectFields): ProjectRecord
    suspend fun updateProject(original: ProjectRecord, request: ProjectFields): ProjectRecord?
    suspend fun reorderProjects(projectIds: List<String>): List<ProjectRecord>
    suspend fun deleteProject(projectId: String)
}
