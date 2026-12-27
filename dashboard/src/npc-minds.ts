// What the NPC language model page says, kept apart from its components so tests can reach it.

/** What NPCs send to the model, said where the model is chosen. */
export const SENT =
  'NPCs send each duel’s state and the player’s chat in it to this provider. One running on the same machine as the server keeps them there.'

/** How long typing must pause before the address is asked for its models. */
export const LIST_AFTER = 700

export const PLAY: Record<string, string> = {
  off: 'Duel bot only',
  guided: 'Guided by the model',
  free: 'Model’s own choice',
  own: 'Plays as the character',
}

/** The address is one the server takes: http or https, something after it. */
export const addressOk = (url: string) => /^https?:\/\/\S+$/i.test(url.trim())

/** Which NPCs, in a line: every NPC, or the first names and how many more. */
export function chosenLine(npcs: string) {
  const names = npcs
    .split(',')
    .map((n) => n.trim())
    .filter(Boolean)
  if (names.length === 0 || (names.length === 1 && names[0].toLowerCase() === 'all'))
    return 'Every NPC.'
  if (names.length === 1) return `${names[0]} only.`
  if (names.length === 2) return `${names[0]} and ${names[1]}.`
  return `${names[0]}, ${names[1]} and ${names.length - 2} more.`
}

/** `base`, or with the first free number, so no provider in the list but `except` has the name. */
export function uniqueName(
  providers: { id: string; name: string }[],
  base: string,
  except?: string,
) {
  const taken = (name: string) =>
    providers.some((p) => p.id !== except && p.name.toLowerCase() === name.toLowerCase())
  if (!taken(base)) return base
  let n = 2
  while (taken(`${base} ${n}`)) n++
  return `${base} ${n}`
}

/** The models the list shows for what is typed: a whole model's name (one just picked) doesn't narrow it. */
export function matching(models: string[], typed: string) {
  const query = typed.trim().toLowerCase()
  if (!query || models.some((m) => m.toLowerCase() === query)) return models
  return models.filter((m) => m.toLowerCase().includes(query))
}
