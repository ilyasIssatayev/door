import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { getAuthProvider } from '@/auth'

const API_BASE = import.meta.env.VITE_API_BASE_URL ?? 'http://localhost:8080'

type Status = 'idle' | 'arming' | 'armed' | 'unauthorized' | 'error'

export const useDoorsStore = defineStore('doors', () => {
  const status = ref<Status>('idle')
  const armedUntil = ref(0)
  const now = ref(Date.now())
  let ticker: ReturnType<typeof setInterval> | undefined

  const secondsLeft = computed(() => Math.max(0, Math.ceil((armedUntil.value - now.value) / 1000)))

  function startCountdown() {
    clearInterval(ticker)
    ticker = setInterval(() => {
      now.value = Date.now()
      if (secondsLeft.value === 0) {
        clearInterval(ticker)
        status.value = 'idle'
      }
    }, 250)
  }

  async function openDoor() {
    status.value = 'arming'
    const auth = getAuthProvider()
    try {
      const res = await fetch(`${API_BASE}/openDoor`, {
        method: 'POST',
        headers: await auth.headers(),
      })
      if (res.status === 401) {
        auth.onUnauthorized()
        status.value = 'unauthorized'
        return
      }
      if (!res.ok) throw new Error(`HTTP ${res.status}`)
      const body: { armedUntilMs: number } = await res.json()
      armedUntil.value = body.armedUntilMs
      now.value = Date.now()
      status.value = 'armed'
      startCountdown()
    } catch {
      status.value = 'error'
    }
  }

  return { status, secondsLeft, openDoor }
})
