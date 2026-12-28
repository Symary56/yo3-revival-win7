#ifndef YO3_PILE_LOOK_LOGIC_H
#define YO3_PILE_LOOK_LOGIC_H
/* Which place under the pointer asks to be looked through while the duel plays (pile-look.h): an Extra Deck pile. The
 * hovered place's word: bit 0 the side, bits 1-5 the zone, bits 6-13 the index, 0x4000 hovering. No Windows calls:
 * pile-look-test.c runs it. */
#define YO3_ZONE_EXTRA 0xcu
/* The pile's place as a card command names it (side | zone << 8), or -1. */
static int yo3_pile_look(unsigned word) {
    if(!(word&0x4000u) || (word>>1&0x1fu)!=YO3_ZONE_EXTRA) return -1;
    return (int)((word&1u) | YO3_ZONE_EXTRA<<8);
}
#endif
