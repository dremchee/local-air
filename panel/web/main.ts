import { createApp } from 'vue';

import { request } from './api';
import App from './App.vue';
import { router } from './router';

// Keep the startup spinner visible through a transient connection failure.
async function initialLanguage() {
  let delay = 1000;
  for (;;) {
    try {
      return await request('locale');
    } catch {
      await new Promise((resolve) => setTimeout(resolve, delay));
      delay = Math.min(delay * 2, 30000);
    }
  }
}
async function start() {
  const app = createApp(App, { language: await initialLanguage() });
  app.use(router);
  await router.isReady();
  app.mount('#app');
}
void start();
