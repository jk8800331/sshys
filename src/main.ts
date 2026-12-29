import { createApp } from 'vue'
import '@xterm/xterm/css/xterm.css'
import './style.css'
import { initI18n } from '@/i18n'
import App from './App.vue'

initI18n()
createApp(App).mount('#app')
