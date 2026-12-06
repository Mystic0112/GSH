package com.gorila.gsh.mobile.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import com.gorila.gsh.mobile.data.GshRepository

class GshViewModelFactory(private val repository: GshRepository) : ViewModelProvider.Factory {
    @Suppress("UNCHECKED_CAST")
    override fun <T : ViewModel> create(modelClass: Class<T>): T {
        require(modelClass.isAssignableFrom(GshViewModel::class.java))
        return GshViewModel(repository) as T
    }
}
