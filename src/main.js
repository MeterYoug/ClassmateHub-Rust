import { createApp } from 'vue'
import { ElLoading } from 'element-plus'
import 'element-plus/dist/index.css'
import './theme/tokens.css'
import { initTheme } from './theme/themes.js'
import App from './App.vue'
import './style.css'
import './management.css'

initTheme()
createApp(App).use(ElLoading).mount('#app')
