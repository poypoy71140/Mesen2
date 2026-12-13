#pragma once
#include "pch.h"
#include <algorithm>
#include "Shared/Speedrun/SpeedrunTimer.h"
#include "Shared/Emulator.h"
#include "Shared/MemoryType.h"
#include "Shared/SettingTypes.h"
#include "Utilities/VirtualFile.h"

//Super Mario Bros. (NES)
//RAM addresses (from the SMB disassembly):
//  $0770 OperMode             0 = title/demo, 1 = game, 2 = victory, 3 = game over
//  $075F WorldNumber          0-7
//  $075C LevelNumber          0-3
//  $000E GameEngineSubroutine 4 = flagpole slide
//Start: OperMode 0 -> 1 (Start pressed on the title screen)
//Splits: flagpole grabbed, axe touched (OperMode -> 2), warp zone (level changes without a split)
//End: axe touched in world 8 (8-4)
class SmbSpeedrunGame final : public ISpeedrunGame
{
private:
	enum Index { OperMode = 0, World = 1, Level = 2, EngineState = 3 };

public:
	string GetId() override { return "smb1"; }
	string GetName() override { return "Super Mario Bros."; }

	bool IsMatch(Emulator* emu) override
	{
		if(emu->GetConsoleType() != ConsoleType::Nes) {
			return false;
		}

		//SMB1 is a 32 KB NROM game
		if(emu->GetMemory(MemoryType::NesPrgRom).Size != 0x8000) {
			return false;
		}

		string name = emu->GetRomInfo().RomFile.GetFileName();
		std::transform(name.begin(), name.end(), name.begin(), ::tolower);
		bool nameMatch = name.find("super mario bros") != string::npos || name.rfind("smb", 0) == 0;
		bool isOtherGame = name.find("bros. 2") != string::npos || name.find("bros 2") != string::npos ||
			name.find("bros. 3") != string::npos || name.find("bros 3") != string::npos ||
			name.find("lost levels") != string::npos || name.find("smb2") != string::npos || name.find("smb3") != string::npos;
		return nameMatch && !isOtherGame;
	}

	SpeedrunSnapshot Read(Emulator* emu) override
	{
		SpeedrunSnapshot s = {};
		ConsoleMemoryInfo ram = emu->GetMemory(MemoryType::NesInternalRam);
		if(ram.Memory && ram.Size >= 0x800) {
			uint8_t* mem = (uint8_t*)ram.Memory;
			s.Values[OperMode] = mem[0x770];
			s.Values[World] = mem[0x75F];
			s.Values[Level] = mem[0x75C];
			s.Values[EngineState] = mem[0x0E];
		}
		return s;
	}

	bool IsNewLevel(const SpeedrunSnapshot& prev, const SpeedrunSnapshot& cur) override
	{
		return prev.Values[World] != cur.Values[World] || prev.Values[Level] != cur.Values[Level];
	}

	SpeedrunEvent GetEvent(const SpeedrunSnapshot& prev, const SpeedrunSnapshot& cur, bool running, bool splitDoneInLevel) override
	{
		uint8_t prevMode = prev.Values[OperMode];
		uint8_t mode = cur.Values[OperMode];

		if(prevMode == 0 && mode == 1) {
			return SpeedrunEvent::Start;
		}
		if(prevMode != 0 && mode == 0) {
			return SpeedrunEvent::BackToTitle;
		}
		if(!running) {
			return SpeedrunEvent::None;
		}

		//Axe touched: the game switches to victory mode
		if(prevMode == 1 && mode == 2) {
			return cur.Values[World] == 7 ? SpeedrunEvent::Finish : SpeedrunEvent::Split;
		}

		//Flagpole grabbed
		if(prev.Values[EngineState] != 4 && cur.Values[EngineState] == 4) {
			return SpeedrunEvent::Split;
		}

		//Level changed without a flagpole or an axe: warp zone
		if(IsNewLevel(prev, cur) && !splitDoneInLevel) {
			return SpeedrunEvent::SplitWarp;
		}

		return SpeedrunEvent::None;
	}

	string GetLevelName(const SpeedrunSnapshot& s) override
	{
		return std::to_string(s.Values[World] + 1) + "-" + std::to_string(s.Values[Level] + 1);
	}
};
