/**
 * Pluggable client auth. Replace the default provider with your identity
 * integration (e.g. MSAL / Entra ID) via `setAuthProvider` in main.ts.
 */
export interface AuthProvider {
  /** Headers attached to every backend request. */
  headers(): Promise<Record<string, string>>
  /** Called when the backend answers 401. */
  onUnauthorized(): void
}

const TOKEN_KEY = 'door.clientToken'

/** Placeholder: a bearer token pasted by the user, kept in localStorage. */
export const localTokenAuth = {
  async headers(): Promise<Record<string, string>> {
    const token = localStorage.getItem(TOKEN_KEY)
    return token ? { Authorization: `Bearer ${token}` } : {}
  },
  onUnauthorized() {
    localStorage.removeItem(TOKEN_KEY)
  },
  setToken: (token: string) => localStorage.setItem(TOKEN_KEY, token),
}

let provider: AuthProvider = localTokenAuth

export function setAuthProvider(p: AuthProvider) {
  provider = p
}

export function getAuthProvider(): AuthProvider {
  return provider
}
