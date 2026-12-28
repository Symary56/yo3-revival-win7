#ifndef YO3_PARTNER_SWORDS_H
#define YO3_PARTNER_SWORDS_H
/* The swords over the monsters that can attack, for the partner of the duelist who chooses (tag duels, 2026-12-28). The
 * game draws them only as it starts waiting for its own player in the Battle Phase (DuelBattle 0x4F8A90 case 4: effect
 * 0x3C with a bit per monster zone, its id kept at battle+0x64). The server's marker 0x5FB {zones} (crates/yo3-server/
 * src/translate/mod.rs, ATTACKERS) draws the same without the wait, and keeps it at the same place: so the game takes it
 * down itself with an attack or the Battle Phase's end (commands 0xB, 0xC and 0xE), as its own. DuelBattle is scene+0xA8
 * (the scene's busy check, 0x515300), the effects scene+0xC4. */
void partner_swords_command(const uint32_t *params, void *scene) {
    BYTE *battle=scene?*(BYTE **)((BYTE *)scene+0xa8):NULL;
    void *effects=scene?*(void **)((BYTE *)scene+0xc4):NULL;
    if(!battle || !effects || *(void **)battle!=game_address(0x7b2174)) return; /* not DuelBattle: another build */
    usable_lights_remove(effects,(int *)(battle+0x64));
    uint32_t zones=params[0]&0x1fu;
    if(!zones) return;
    static const float one[3]={1.0f,1.0f,1.0f};
    *(int *)(battle+0x64)=((UsableSpawn)(*(DWORD **)effects)[0x68/4])(effects,-1,0,NULL,0x3c,one,one,zones);
}
#endif
