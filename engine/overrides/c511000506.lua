--Spell Books from the Pot (Anime)
-- YO3 Revival: "Both players draw 3 cards" is activatable by a player who can draw even while the opponent can't
-- (Orichalcos Gigas): whoever can draw does. Upstream wanted both able to. A player who can draw still needs 3 cards in
-- the Deck.
local s,id=GetID()
function s.initial_effect(c)
	--Activate
	local e1=Effect.CreateEffect(c)
	e1:SetType(EFFECT_TYPE_ACTIVATE)
	e1:SetCategory(CATEGORY_DRAW)
	e1:SetCode(EVENT_FREE_CHAIN)
	e1:SetTarget(s.target)
	e1:SetOperation(s.activate)
	c:RegisterEffect(e1)
end
function s.target(e,tp,eg,ep,ev,re,r,rp,chk)
	if chk==0 then return Duel.IsPlayerCanDraw(tp,3) and (not Duel.IsPlayerCanDraw(1-tp) or Duel.IsPlayerCanDraw(1-tp,3)) end
	Duel.SetOperationInfo(0,CATEGORY_DRAW,nil,0,PLAYER_ALL,3)
end
function s.activate(e,tp,eg,ep,ev,re,r,rp)
	Duel.Draw(tp,3,REASON_EFFECT)
	Duel.Draw(1-tp,3,REASON_EFFECT)
end
