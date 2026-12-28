#ifndef YO3_ATTACK_SWORDS_H
#define YO3_ATTACK_SWORDS_H
/* The swords over the monsters that can attack, for everyone but the duelist who chooses (2026-12-28). The game draws them
 * only as it starts waiting for its own player in the Battle Phase (DuelBattle 0x4F8A90 case 4: effect 0x3C with a bit per
 * monster zone, its id kept at battle+0x64). The server's marker 0x5FB {zones, held} (crates/yo3-server/src/translate/mod.rs,
 * ATTACKERS) draws the same without the wait, and keeps it at the same place: so the game takes it down itself with an
 * attack or the Battle Phase's end (commands 0xB, 0xC and 0xE), as its own. The effect is one of those placed by a mask of
 * bit zone + 16 * side (0x4E55A0: byte +0x12 of its picture 0x35's entry at 0x809380), side 1 across the field, where it
 * turns the picture round. Held, a computer chooses, whose attack is the next command: the scene's command step waits
 * YO3_SWORDS_HELD_MS, or the swords would be gone in a frame. DuelBattle is scene+0xA8 (the scene's busy check, 0x515300),
 * the effects scene+0xC4. */
#define YO3_SWORDS_HELD_MS 700u
static struct { void *scene; DWORD started; int active; } attack_swords;
void attack_swords_command(const uint32_t *params, void *scene) {
    attack_swords.active=0;
    BYTE *battle=scene?*(BYTE **)((BYTE *)scene+0xa8):NULL;
    void *effects=scene?*(void **)((BYTE *)scene+0xc4):NULL;
    if(!battle || !effects || *(void **)battle!=game_address(0x7b2174)) return; /* not DuelBattle: another build */
    usable_lights_remove(effects,(int *)(battle+0x64));
    uint32_t zones=params[0]&0x1f001fu;
    if(!zones) return;
    static const float one[3]={1.0f,1.0f,1.0f};
    *(int *)(battle+0x64)=((UsableSpawn)(*(DWORD **)effects)[0x68/4])(effects,-1,0,NULL,0x3c,one,one,zones);
    if(params[1]) { attack_swords.scene=scene; attack_swords.started=GetTickCount(); attack_swords.active=1; }
}
/* Each frame of the duel scene. Returns whether the duel's commands wait. */
int attack_swords_frame(void *scene) {
    if(attack_swords.active && (scene!=attack_swords.scene || GetTickCount()-attack_swords.started>=YO3_SWORDS_HELD_MS)) attack_swords.active=0;
    return attack_swords.active;
}
#endif
