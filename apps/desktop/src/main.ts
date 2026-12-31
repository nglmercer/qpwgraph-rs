import "./app.css"
import "virtual:windrust.css"
import { createPinia } from "pinia"
import { createApp } from "vue"
import App from "./App.vue"
import RemoteApp from "./RemoteApp.vue"

const root = location.hostname === "appassets.androidplatform.net" ? RemoteApp : App
createApp(root).use(createPinia()).mount("#app")
