--オレイカルコスの結界
--The Seal of Orichalcos
-- YO3 Revival (the owner's rule, 2026-12-27): the opponent activating another Field Spell is an attempt to destroy the
-- Seal like any other, so the Seal's once-per-turn protection stops it. Only one Field Spell can be face-up under the
-- duel's 2011 rules: the core switches the older one off as the new one resolves and then destroys it by the rule
-- (processor.cpp, solve_chain), which upstream's protection (effects only) let through. Here the Seal faces that rule first:
-- if it survives, the new Field Spell is destroyed instead; a second attempt that turn destroys the Seal.
local s,id=GetID()
function s.initial_effect(c)
	--Activate
	local e1=Effect.CreateEffect(c)
	e1:SetCategory(CATEGORY_DESTROY)
	e1:SetType(EFFECT_TYPE_ACTIVATE)
	e1:SetCode(EVENT_FREE_CHAIN)
	e1:SetCountLimit(1,id,EFFECT_COUNT_CODE_OATH+EFFECT_COUNT_CODE_DUEL)
	e1:SetTarget(s.acttg)
	e1:SetOperation(s.actop)
	c:RegisterEffect(e1)
	--You cannot Special Summon monsters from the Extra Deck
	local e2=Effect.CreateEffect(c)
	e2:SetType(EFFECT_TYPE_FIELD)
	e2:SetRange(LOCATION_FZONE)
	e2:SetCode(EFFECT_CANNOT_SPECIAL_SUMMON)
	e2:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
	e2:SetTargetRange(1,0)
	e2:SetTarget(s.sumlimit)
	c:RegisterEffect(e2)
	--All monsters you control gain 500 ATK
	local e3=Effect.CreateEffect(c)
	e3:SetType(EFFECT_TYPE_FIELD)
	e3:SetRange(LOCATION_FZONE)
	e3:SetCode(EFFECT_UPDATE_ATTACK)
	e3:SetTargetRange(LOCATION_MZONE,0)
	e3:SetValue(500)
	c:RegisterEffect(e3)
	--Cannot be destroyed by effects, or replaced by the opponent's Field Spell, once per turn
	local e4=Effect.CreateEffect(c)
	e4:SetType(EFFECT_TYPE_SINGLE)
	e4:SetProperty(EFFECT_FLAG_SINGLE_RANGE)
	e4:SetRange(LOCATION_FZONE)
	e4:SetCode(EFFECT_INDESTRUCTABLE_COUNT)
	e4:SetCountLimit(1)
	e4:SetValue(s.valcon)
	c:RegisterEffect(e4)
	--Monsters with the lowest attacks cannot be targeted by attacks
	local e5=Effect.CreateEffect(c)
	e5:SetType(EFFECT_TYPE_FIELD)
	e5:SetCode(EFFECT_CANNOT_SELECT_BATTLE_TARGET)
	e5:SetRange(LOCATION_FZONE)
	e5:SetTargetRange(0,LOCATION_MZONE)
	e5:SetCondition(s.atkcon)
	e5:SetValue(s.atlimit)
	c:RegisterEffect(e5)
	--clock lizard
	aux.addContinuousLizardCheck(c,LOCATION_FZONE)
	--A Field Spell the opponent activated has resolved, and the core is about to destroy this card by the rule
	aux.GlobalCheck(s,function()
		local ge1=Effect.GlobalEffect()
		ge1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
		ge1:SetCode(EVENT_CHAIN_SOLVED)
		ge1:SetOperation(s.attempt)
		Duel.RegisterEffect(ge1,0)
	end)
end
function s.sealof(p)
	local tc=Duel.GetFieldCard(p,LOCATION_FZONE,0)
	return tc and tc:IsFaceup() and tc:IsOriginalCode(id) and tc or nil
end
function s.attempt(e,tp,eg,ep,ev,re,r,rp)
	local fc=re:GetHandler()
	if not (re:IsHasType(EFFECT_TYPE_ACTIVATE) and fc:IsType(TYPE_FIELD) and fc:IsLocation(LOCATION_FZONE)) then return end
	local tc=s.sealof(1-fc:GetControler())
	if not tc then return end
	--The core switched it off as the other one resolved: its protection works again for this attempt, marked by the flag
	tc:SetStatus(STATUS_EFFECT_ENABLED,true)
	tc:RegisterFlagEffect(id,RESET_EVENT+RESETS_STANDARD+RESET_CHAIN,0,1)
	Duel.Destroy(tc,REASON_RULE)
	if not (tc:IsLocation(LOCATION_FZONE) and tc:IsFaceup()) then return end
	tc:ResetFlagEffect(id)
	Duel.Destroy(fc,REASON_RULE)
end
function s.desfilter(c)
	return c:IsSpecialSummoned()
end
function s.acttg(e,tp,eg,ep,ev,re,r,rp,chk)
	if chk==0 then return true end
	local g=Duel.GetMatchingGroup(s.desfilter,tp,LOCATION_MZONE,0,nil)
	Duel.SetOperationInfo(0,CATEGORY_DESTROY,g,#g,0,0)
end
function s.actop(e,tp,eg,ep,ev,re,r,rp)
	local g=Duel.GetMatchingGroup(s.desfilter,tp,LOCATION_MZONE,0,nil)
	if #g>0 then
		Duel.Destroy(g,REASON_EFFECT)
	end
end
function s.negdcon(e,tp,eg,ep,ev,re,r,rp)
	return re==e:GetLabelObject() and re:IsHasType(EFFECT_TYPE_ACTIVATE)
end
function s.negdop(e)
	Duel.ResetFlagEffect(e:GetHandlerPlayer(),id)
end
function s.sumlimit(e,c,sump,sumtype,sumpos,targetp)
	return c:IsLocation(LOCATION_EXTRA)
end
function s.valcon(e,re,r,rp)
	return (r&REASON_EFFECT)~=0 or ((r&REASON_RULE)~=0 and e:GetHandler():GetFlagEffect(id)>0)
end
function s.atkcon(e)
	return Duel.IsExistingMatchingCard(Card.IsPosition,e:GetHandlerPlayer(),LOCATION_MZONE,0,2,nil,POS_FACEUP_ATTACK)
end
function s.atkfilter(c,atk)
	return c:IsFaceup() and c:GetAttack()<atk
end
function s.atlimit(e,c)
	return c:IsFaceup() and not Duel.IsExistingMatchingCard(s.atkfilter,e:GetHandlerPlayer(),LOCATION_MZONE,0,1,c,c:GetAttack())
end
