#ifndef YO3_PILE_LOOK_H
#define YO3_PILE_LOOK_H
/* A tag duel's partner's Extra Deck can be looked through while they play (docs/protocol.md, "A partner's cards"). The
 * game takes clicks on a pile only while it waits on the player, so a click there meanwhile (chain-stop.h's message
 * hook, which counts the same clicks) asks the server: duelRequestName 0x7A1B {place}, sent from the next scene update.
 * The server answers with the card list, or with nothing (crates/yo3-server/src/table/mod.rs, `look`). The pile is the
 * one under the pointer: DuelFieldManager (scene+0x90) +0x1EC, which every mouse move keeps (0x50B700); its +0x1E3 is
 * whether the game takes clicks, so off here. */
#include "pile-look-logic.h"
#define YO3_REVIVAL_LOOK 0x7a1bu
static void *pile_look_scene;
static int pile_look_pending=-1;

/* A press while the duel plays: whether it was on a pile to look through. */
static int pile_look_press(void) {
    BYTE *fm=pile_look_scene?*(BYTE **)((BYTE *)pile_look_scene+0x90):NULL;
    int place=fm?yo3_pile_look(*(unsigned short *)(fm+0x1ec)):-1;
    if(place<0) return 0;
    pile_look_pending=place;
    return 1;
}

/* Each duel scene update, on the game thread. */
static void pile_look_poll(void *scene) {
    pile_look_scene=scene;
    if(pile_look_pending<0) return;
    duel_request_send(YO3_REVIVAL_LOOK,"place",(uint32_t)pile_look_pending);
    pile_look_pending=-1;
    starter_log("[YO3 MOD] pile look: asked\r\n");
}
#endif
