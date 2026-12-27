const PASS = /^#pass=([0-9a-f]{64})$/

/**
 * The pass YO3 Revival opened this page with (your own server, #139), taken out of the address at once: it is good once,
 * and must not stay in the history or be copied with the link. A fragment is never sent to a server.
 */
function takeOwnerPass() {
  const { location, history } = window
  const pass = PASS.exec(location.hash)?.[1]
  if (location.hash.startsWith('#pass='))
    history.replaceState(null, '', location.pathname + location.search)
  return pass
}

/** Read once, before the router or anything else sees the address (main.tsx imports this first). */
export const openedWith = takeOwnerPass()
