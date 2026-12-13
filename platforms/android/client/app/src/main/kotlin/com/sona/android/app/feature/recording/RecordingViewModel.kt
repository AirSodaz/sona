package com.sona.android.app.feature.recording

import com.sona.android.application.recording.RecordingProject
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.application.recording.LiveRecordingController
import kotlinx.coroutines.launch

class RecordingViewModel(
    private val controller: LiveRecordingController,
) : ViewModel() {
    val state = controller.state

    fun startRecording(project: RecordingProject? = null) {
        viewModelScope.launch { controller.start(project) }
    }

    fun stopRecording() {
        viewModelScope.launch { controller.stop() }
    }

    fun pauseRecording() {
        viewModelScope.launch { controller.pause() }
    }

    fun resumeRecording() {
        viewModelScope.launch { controller.resume() }
    }

    companion object {
        fun factory(
            controller: LiveRecordingController,
        ): ViewModelProvider.Factory = object : ViewModelProvider.Factory {
            @Suppress("UNCHECKED_CAST")
            override fun <T : ViewModel> create(modelClass: Class<T>): T {
                require(modelClass.isAssignableFrom(RecordingViewModel::class.java))
                return RecordingViewModel(controller) as T
            }
        }
    }
}
