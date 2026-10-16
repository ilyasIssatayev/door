<script setup lang="ts">
import { ref } from 'vue'
import { localTokenAuth } from '@/auth'
import { useDoorsStore } from '@/stores/doors'

const doors = useDoorsStore()
const tokenInput = ref('')

function saveToken() {
  if (!tokenInput.value.trim()) return
  localTokenAuth.setToken(tokenInput.value.trim())
  tokenInput.value = ''
  doors.openDoor()
}
</script>

<template>
  <main class="screen">
    <h1>Door Opener</h1>

    <button :disabled="doors.status === 'arming'" @click="doors.openDoor()">
      {{ doors.status === 'arming' ? 'Sending…' : 'Open Door' }}
    </button>

    <p v-if="doors.status === 'armed'" class="status ok">
      Door armed. Ring the intercom within {{ doors.secondsLeft }}s.
    </p>
    <p v-else-if="doors.status === 'error'" class="status error">Could not reach the server.</p>

    <form v-if="doors.status === 'unauthorized'" class="token" @submit.prevent="saveToken">
      <label for="token">Access token</label>
      <input id="token" v-model="tokenInput" type="password" autocomplete="off" />
      <button type="submit">Save</button>
    </form>
  </main>
</template>

<style scoped>
.screen {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 1.5rem;
  min-height: 100vh;
  padding: 2rem;
  text-align: center;
}

button {
  font-size: 1.25rem;
  padding: 1rem 2.5rem;
  border-radius: 999px;
  border: none;
  background: #1e293b;
  color: #f8fafc;
  cursor: pointer;
}

button:disabled {
  opacity: 0.6;
  cursor: wait;
}

.status.ok {
  color: #16a34a;
}

.status.error {
  color: #dc2626;
}

.token {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  width: min(100%, 20rem);
}

.token input {
  padding: 0.75rem;
  font-size: 1rem;
}

.token button {
  font-size: 1rem;
  padding: 0.75rem;
}
</style>
