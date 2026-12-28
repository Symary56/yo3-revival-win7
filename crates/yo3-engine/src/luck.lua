-- Hidden NPC powers. Each duel (including a search copy) has its own Lua state. Only the server
-- assigns these seats. Use the core's seeded random numbers so a recording plays the same duel.
YO3Luck={}
local seats={[0]={},[1]={}}
function YO3Luck.Joey(p,waits) seats[p][waits]="joey" end
function YO3Luck.Perfect(p,waits) seats[p][waits]="perfect" end

-- Whether the duelist playing for team `p` is the one whose cards waited as the duel started.
local function waiting(p)
	-- The core swaps at the start of each team's turn except turn one. Before a team's first
	-- turn (including in response to the other player's cards), its starting deck is still out.
	local turns=Duel.GetTurnCount(p)
	return Duel.GetPlayersCount(p)>1 and turns>0 and turns%2==p
end
local function mode(p)
	if not seats[p] then return end
	return seats[p][waiting(p)]
end

-- Foresight changes nothing in the duel: the bot's look-ahead asks for it (bot/mod.rs, at_decision), and
-- keeps the coming tosses as they are for the one who has it. Everyone else imagines them.
local glimpses={[0]={},[1]={}}
function YO3Luck.Foresight(p,waits) glimpses[p][waits]=true end
function YO3Luck.foresees(p) return glimpses[p][waiting(p)]==true end

local function code(e)
	local c=e and e:GetHandler()
	return c and c:GetOriginalCode()
end

-- The core's CHOOSE effects keep the toss message, the result read by the script and the
-- opportunity to reroll together. An effect forcing the other player to roll gets no help.
local function choose(event,set,face)
	local e=Effect.GlobalEffect()
	e:SetType(EFFECT_TYPE_FIELD|EFFECT_TYPE_CONTINUOUS)
	e:SetCode(event)
	e:SetCondition(function(_,tp,eg,ep,ev,re,r,rp) return ep==rp and mode(ep)~=nil end)
	e:SetOperation(function(_,tp,eg,p,ev,re)
		local n,other=ev&0xff,ev>>16
		local lucky=mode(p)=="perfect" or Duel.GetRandomNumber(1,10)<=9 or YO3Luck.preview
		local out={}
		for i=1,n do out[i]=face(p,re,code(re),i,lucky) end
		-- TossDice can include an opponent's dice in the same call (Dice Jar).
		for i=1,other do out[n+i]=Duel.GetRandomNumber(1,6) end
		set(table.unpack(out))
	end)
	Duel.RegisterEffect(e,0)
end

-- Keep the actual announcement and its client hint. Match the call only on the effect that
-- made it (Time Wizard, Fairy Box, etc.). On an unassisted toss either call has the same chance.
local announceCoin,calls=Duel.AnnounceCoin,{}
function Duel.AnnounceCoin(p,...)
	local face=announceCoin(p,...)
	if mode(p) then calls[p]={effect=Duel.GetReasonEffect(),face=face} end
	return face
end
local tails={
	[62892347]=true,[511016002]=true, -- Arcana Force 0 - The Fool
	[72321198]=true,[100000106]=true, -- Arcana Force XII - The Hangman
	[100000114]=true, -- Sowing of the Fool
}
choose(EFFECT_TOSS_COIN_CHOOSE,Duel.SetCoinResult,function(p,e,id,i,lucky)
	local face=tails[id] and COIN_TAILS or COIN_HEADS
	local call=calls[p]
	if call and call.effect==e then
		face=call.face
	elseif id==76302448 then -- Arcana Spread can revive a coin tosser if the Deck has no target.
		local function fromDeck(c)
			return c:IsLevelBelow(4) and c:IsSetCard(SET_ARCANA_FORCE) and c:IsCanBeSpecialSummoned(e,0,p,false,false)
		end
		if not Duel.IsExistingMatchingCard(fromDeck,p,LOCATION_DECK,0,1,nil) then face=COIN_TAILS end
	elseif id==511001477 then -- Ace of Wand heals or damages the controllers of the destroyed monsters.
		-- Link zero is this continuous toss chooser. The current numbered link is the card itself.
		local group=Duel.GetChainEvent(Duel.GetCurrentChain())
		local mine,theirs=0,0
		if group then
			for c in aux.Next(group) do
				if c:IsPreviousLocation(LOCATION_MZONE) and c:IsReason(REASON_EFFECT) then
					if c:IsPreviousControler(p) then mine=mine+c:GetPreviousAttackOnField()
					else theirs=theirs+c:GetPreviousAttackOnField() end
				end
			end
		end
		if theirs>mine and mine<Duel.GetLP(p) then face=COIN_TAILS end
	elseif id==2196767 and i==3 and Duel.GetFieldGroupCount(p,0,LOCATION_MZONE)==0 then
		face=COIN_TAILS -- Gambler of Legend: two heads discard when there is nothing to destroy.
	elseif id==87751584 and i>Duel.GetFieldGroupCount(p,0,LOCATION_MZONE) then
		face=COIN_TAILS -- Gatling Dragon must also destroy its own monsters if it runs out of targets.
	end
	if not lucky and Duel.GetRandomNumber(0,1)==0 then return 1-face end
	return face
end)

local dice={
	[84290642]=5, -- Snipe Hunter misses on 1 and 6
	[97642679]=1, -- Dark Master - Zorc
	[72192100]=3,[9603356]=3,[73219648]=3,[8581705]=5,[35975813]=5, -- Archfiends
}
choose(EFFECT_TOSS_DICE_CHOOSE,Duel.SetDiceResult,function(p,e,id,i,lucky)
	if not lucky then return Duel.GetRandomNumber(1,6) end
	if id==38299233 or id==46303688 then -- Needle Wall (6 rolls again), Roulette Barrel
		local best,roll=-1,1
		for c in aux.Next(Duel.GetFieldGroup(p,0,LOCATION_MZONE)) do
			local n=id==38299233 and c:GetSequence()+1 or c:GetLevel()
			if n>=1 and n<=(id==38299233 and 5 or 6) and c:GetAttack()>best then
				best,roll=c:GetAttack(),n
			end
		end
		return roll
	elseif id==41139112 or id==511000480 then -- Summon Dice: high Level from hand, revival, extra Normal Summon
		local function high(c)
			return c:IsLevelAbove(5) and (id==511000480 or c:IsCanBeSpecialSummoned(e,0,p,false,false))
		end
		if Duel.IsExistingMatchingCard(high,p,LOCATION_HAND,0,1,nil) then return 6 end
		if Duel.IsExistingMatchingCard(aux.NecroValleyFilter(Card.IsCanBeSpecialSummoned),p,LOCATION_GRAVE,0,1,nil,e,0,p,false,false) then return 4 end
		return 2
	elseif id==511001675 then -- Star Blaster needs the target's new Level to match a monster in hand.
		local targets=Duel.GetChainInfo(Duel.GetCurrentChain(),CHAININFO_TARGET_CARDS)
		local target=targets and targets:GetFirst()
		local best,roll=-1,6
		if target then
			for c in aux.Next(Duel.GetFieldGroup(p,LOCATION_HAND,0)) do
				local n=c:GetLevel()-target:GetLevel()
				if n>=1 and n<=6 and c:IsCanBeSpecialSummoned(e,0,p,false,false) and c:GetAttack()>best then
					best,roll=c:GetAttack(),n
				end
			end
		end
		return roll
	elseif id==16135253 then -- Agido revives a Fairy of the rolled Level (6 includes higher Levels).
		local best,roll=-1,6
		for c in aux.Next(Duel.GetFieldGroup(p,LOCATION_GRAVE,0)) do
			if c:IsRace(RACE_FAIRY) and c:GetLevel()>0 and c:IsCanBeSpecialSummoned(e,0,p,false,false) and c:GetAttack()>best then
				best,roll=c:GetAttack(),math.min(c:GetLevel(),6)
			end
		end
		return roll
	elseif id==32015116 then -- Blind Destruction hits both fields.
		local loss={0,0,0,0,0,0}
		for c in aux.Next(Duel.GetFieldGroup(p,LOCATION_MZONE,LOCATION_MZONE)) do
			local n=math.min(c:GetLevel(),6)
			if c:IsFaceup() and n>0 then
				loss[n]=loss[n]+(c:IsControler(p) and -1 or 1)*(1+c:GetAttack())
			end
		end
		local roll=1
		for n=2,6 do if loss[n]>loss[roll] then roll=n end end
		return roll
	elseif id==36708764 then -- Roulette Spider: win with damage when possible, else destroy.
		local attacker=Duel.GetAttacker()
		return attacker and attacker:GetAttack()>=Duel.GetLP(1-p) and 5 or 6
	elseif id==76895648 then -- Dangerous Machine Type-6 destroys itself on 6.
		return Duel.GetFieldGroupCount(p,0,LOCATION_MZONE)>0 and 5 or 3
	elseif id==511001142 then -- Roll of Fate draws and banishes the same number.
		return math.min(6,math.max(1,(Duel.GetFieldGroupCount(p,LOCATION_DECK,0)-1)//2))
	end
	return dice[id] or 6
end)

-- Rank real candidates. Keep ties in the core's stable card order. A random discard wants a
-- different card from a random gain. The score is deliberately local: no extra hidden-hand
-- prompt is exposed to either client or to the bot.
local function value(c)
	return c:IsMonster() and math.max(0,c:GetAttack(),c:GetDefense()) or 1600
end
local function best(g,count,score)
	local chosen=Group.CreateGroup()
	for i=1,math.min(count,#g) do
		local winner,high
		for c in aux.Next(g) do
			if not chosen:IsContains(c) then
				local v=score(c)
				if v and (not high or v>high) then winner,high=c,v end
			end
		end
		if not winner then break end
		chosen:AddCard(winner)
	end
	return chosen
end

-- Named guesses read the real top at declaration time. If another link changes it before the
-- effect resolves, the guess stands. Leave unrelated declarations and player prompts alone.
local top=Duel.GetDecktopGroup
local ownName={
	[39913299]=true,[22796548]=true,[72403299]=true,[511000472]=true, -- True Name, Oath, Diviner, Miracle Draw
}
local theirName={[511000471]=true,[98715423]=true} -- Drawber, Gravekeeper's Trap
local announceCard=Duel.AnnounceCard
function Duel.AnnounceCard(p,...)
	local id=code(Duel.GetReasonEffect())
	if mode(p)=="perfect" then
		local c
		if ownName[id] or theirName[id] then
			c=top(ownName[id] and p or 1-p,1):GetFirst()
		elseif id==15800838 then -- Mind Crush discards every copy of the declared name.
			local hand=Duel.GetFieldGroup(p,0,LOCATION_HAND)
			c=best(hand,1,function(tc)
				if tc:IsType(TYPE_EXTRA|TYPE_TOKEN) then return end
				return (1+value(tc))*hand:FilterCount(Card.IsCode,nil,tc:GetCode())
			end):GetFirst()
		end
		if c and not c:IsType(TYPE_EXTRA|TYPE_TOKEN) then
			local name=c:GetCode()
			Duel.Hint(HINT_CODE,p,name)
			return name
		end
	end
	return announceCard(p,...)
end

-- A type guess can be before a reveal, or just after a draw (Summon Pass).
local function cardType(c)
	if c then return c:IsMonster() and 0 or c:IsSpell() and 1 or 2 end
end
local selectOption,drawn=Duel.SelectOption,{}
function Duel.SelectOption(p,...)
	local a,b,c=...
	if a==70 and b==71 and c==72 and mode(p)=="perfect" then
		local e=Duel.GetReasonEffect()
		local id=code(e)
		local guess
		if id==5990062 or id==1409474 then -- Reversal Quiz, Hazy Flame Sphynx
			guess=cardType(top(p,1):GetFirst())
		elseif id==511001774 and drawn.effect==e then
			guess=drawn.kind
		end
		if guess then
			Duel.Hint(HINT_OPSELECTED,p,70+guess)
			return guess
		end
	end
	return selectOption(p,...)
end

local randomSelect=Group.RandomSelect
function Group.RandomSelect(g,viewer,n,...)
	-- The player shown the roulette isn't necessarily the one who used the effect.
	local p=Duel.GetReasonPlayer()
	local e=Duel.GetReasonEffect()
	local id=code(e)
	if id and n>0 and n<#g and mode(p)=="perfect" then
		g=best(g,n,function(c)
			if id==21597117 or id==511001460 then -- A Hero Emerges, Selection of Fate
				return c:IsCanBeSpecialSummoned(e,0,p,false,false) and value(c)+1 or -value(c)
			end
			local keep=id==511001499 or not c:IsControler(p) or c:IsLocation(LOCATION_DECK) and id~=511000485
			return keep and value(c) or -value(c)
		end)
	end
	-- The core still emits MSG_RANDOM_SELECTED with the original viewer and actual locations.
	return randomSelect(g,viewer,n,...)
end

-- Excavate only at the script's first read during resolution. No change to eligibility checks,
-- the other player's deck, a reversed deck or ordinary draws. The script still reveals, moves
-- and shuffles its own cards. Each predicate describes what that particular effect can use.
local function arrange(p,n,score,g)
	local first=top(p,1):GetFirst()
	if not first or first:IsFaceup() or Duel.IsPlayerAffectedByEffect(p,EFFECT_REVERSE_DECK) then return end
	local chosen=best(g or Duel.GetFieldGroup(p,LOCATION_DECK,0),n,score)
	if #chosen>0 then Duel.MoveToDeckTop(chosen) end
end

local function tuner(c) return c:IsType(TYPE_TUNER) end
local function toHand(c) return c:IsAbleToHand() end
local function equip(c) return c:IsEquipSpell() and c:IsAbleToHand() end
local function magician(c)
	return (c:IsCode(CARD_DARK_MAGICIAN) or c:IsSpellTrap() and c:ListsCode(CARD_DARK_MAGICIAN)) and c:IsAbleToHand()
end
local reveal={
	[24696097]=tuner,[513000012]=tuner, -- Shooting Star Dragon, printed and anime
	[13093792]=function(c) return c:IsNormalSpell() end, -- Diamond Dude
	[15381252]=Card.IsMonster, -- Berserker Soul
	[16404809]=function(c) return c:IsSpellTrap() and c:IsAbleToHand() end, -- Kuribandit
	[10321588]=equip,[511018014]=equip, -- Sunlight Unicorn
	[82099401]=toHand,[84211599]=toHand, -- Crystal Seer, Pot of Prosperity
	[30531525]=function(c,e,p) -- Enchanting Fitting Room
		return c:IsType(TYPE_NORMAL) and c:IsLevelBelow(3) and c:IsCanBeSpecialSummoned(e,0,p,false,false)
	end,
	[66171432]=function(c,e,p) -- Super Koi Koi
		return c:IsSetCard(SET_FLOWER_CARDIAN) and c:IsCanBeSpecialSummoned(e,0,p,true,false)
	end,
	[93542102]=function(c,e,p) -- Morphtronic Celfon
		return c:IsSetCard(SET_MORPHTRONIC) and c:IsLevelBelow(4) and c:IsCanBeSpecialSummoned(e,0,p,true,false)
	end,
	[15521027]=function(c) return c:IsSetCard(SET_MORPHTRONIC) and c:IsAbleToHand() end, -- Smartfon
}
local inspect={
	[47222536]=magician, -- Dark Magical Circle
	[66399675]=function(c) return c:IsType(TYPE_RITUAL) and c:IsAbleToHand() end, -- Gishki Chain
	[98645731]=toHand, -- Pot of Duality
}
local function prepare(p,n,e,filter)
	if filter and p==Duel.GetReasonPlayer() and mode(p)=="perfect" and Duel.IsChainSolving() then
		arrange(p,n,function(c) return filter(c,e,p) and value(c) end)
	end
end
local confirm=Duel.ConfirmDecktop
function Duel.ConfirmDecktop(p,n,...)
	local e=Duel.GetReasonEffect()
	prepare(p,n,e,reveal[code(e)])
	return confirm(p,n,...)
end
function Duel.GetDecktopGroup(p,n,...)
	local e=Duel.GetReasonEffect()
	local id=code(e)
	prepare(p,n,e,inspect[id])
	local g=top(p,n,...)
	if id==511001774 then drawn={effect=e,kind=cardType(g:GetFirst())} end
	return g
end

-- These scripts calculate how far to excavate from the sequences of the matching cards.
-- Arrange before that calculation, using the very group the card found.
local announceLevel,declared=Duel.AnnounceLevel,{}
function Duel.AnnounceLevel(p,...)
	local level=announceLevel(p,...)
	local e=Duel.GetReasonEffect()
	if code(e)==58577036 then declared={effect=e,level=level} end
	return level
end
local matching=Duel.GetMatchingGroup
function Duel.GetMatchingGroup(filter,p,here,there,...)
	local g=matching(filter,p,here,there,...)
	if here==LOCATION_DECK and there==0 and (filter==Card.IsSummonableCard or filter==Card.IsSpellTrap)
		and p==Duel.GetReasonPlayer() and mode(p)=="perfect" and Duel.IsChainSolving() then
		local e=Duel.GetReasonEffect()
		local id=code(e)
		if id==58577036 or id==43040603 then -- Reasoning, Monster Gate
			arrange(p,1,function(c)
				if declared.effect==e and c:GetLevel()==declared.level then return end
				if c:IsCanBeSpecialSummoned(e,0,p,false,false) then return value(c) end
			end,g)
		elseif id==32362575 then -- Magical Merchant
			arrange(p,1,function(c) return c:IsAbleToHand() and value(c) end,g)
		end
	end
	return g
end

-- Heart of the Underdog can start on the normal draw. Let each optional trigger,
-- show and draw happen normally. Stop helping before the last two cards.
local function normal(c) return c:IsMonster() and c:IsType(TYPE_NORMAL) and value(c) end
function YO3Luck.Underdog(p)
	if mode(p)~="perfect" then return false end
	local function active(c) return c:IsFaceup() and c:IsCode(35762283) and not c:IsDisabled() end
	if not Duel.IsExistingMatchingCard(active,p,LOCATION_SZONE,0,1,nil) then return false end
	local g=best(Duel.GetFieldGroup(p,LOCATION_DECK,0),1,normal)
	if #g==0 then return false end
	Duel.MoveToDeckTop(g)
	return true
end
local draw=Duel.Draw
function Duel.Draw(p,n,...)
	-- The anime Berserker Soul uses a revealed draw for each attack instead of ConfirmDecktop.
	-- Keep the final cards as a buffer and never change an unrelated draw or draw multiple cards.
	local id=code(Duel.GetReasonEffect())
	if n==1 and (id==35762283 or id==511600130) and p==Duel.GetReasonPlayer() and mode(p)=="perfect"
		and Duel.GetFieldGroupCount(p,LOCATION_DECK,0)>2 then
		if id==35762283 then arrange(p,1,normal)
		else arrange(p,1,function(c) return c:IsMonster() and value(c) end) end
	end
	return draw(p,n,...)
end
