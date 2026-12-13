#pragma once
#include "pch.h"
#include "Shared/Interfaces/INotificationListener.h"
#include "Utilities/SimpleLock.h"

class Emulator;
class DebugHud;

//Values read from the game's memory once per frame
struct SpeedrunSnapshot
{
	uint8_t Values[8] = {};
};

struct SpeedrunSplit
{
	string Name;
	uint32_t Frames = 0;
};

enum class SpeedrunEvent
{
	None,
	Start,
	Split,
	SplitWarp,
	Finish,
	BackToTitle
};

//Describes how to detect the start, splits and end of a run for one game
class ISpeedrunGame
{
public:
	virtual ~ISpeedrunGame() = default;
	virtual string GetId() = 0;
	virtual string GetName() = 0;
	virtual bool IsMatch(Emulator* emu) = 0;
	virtual SpeedrunSnapshot Read(Emulator* emu) = 0;
	virtual SpeedrunEvent GetEvent(const SpeedrunSnapshot& prev, const SpeedrunSnapshot& cur, bool running, bool splitDoneInLevel) = 0;
	virtual bool IsNewLevel(const SpeedrunSnapshot& prev, const SpeedrunSnapshot& cur) = 0;
	virtual string GetLevelName(const SpeedrunSnapshot& s) = 0;
};

class SpeedrunTimer final : public INotificationListener
{
private:
	Emulator* _emu = nullptr;
	vector<unique_ptr<ISpeedrunGame>> _games;
	ISpeedrunGame* _game = nullptr;

	//Emulation thread state
	SpeedrunSnapshot _prev = {};
	bool _hasPrev = false;
	bool _splitDoneInLevel = false;

	//Shared with the render thread (protected by _lock)
	mutable SimpleLock _lock;
	bool _running = false;
	bool _finished = false;
	uint32_t _frames = 0;
	vector<SpeedrunSplit> _splits;
	vector<SpeedrunSplit> _bestRun;

	void ResetRun();
	void DetectGame();
	string GetBestRunPath();
	void LoadBestRun();
	bool SaveBestRunIfFaster();

	double _fps = 60.0988;

	string FormatTime(uint32_t frames) const;
	string FormatDelta(int32_t frames) const;

public:
	SpeedrunTimer(Emulator* emu);

	void ProcessFrame();
	void ProcessNotification(ConsoleNotificationType type, void* parameter) override;

	//Called by the render thread
	void Draw(DebugHud* hud, uint32_t screenWidth, uint32_t screenHeight) const;
};
