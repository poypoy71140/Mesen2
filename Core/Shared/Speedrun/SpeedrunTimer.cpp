#include "pch.h"
#include <cmath>
#include <iomanip>
#include <sstream>
#include <fstream>
#include "Shared/Speedrun/SpeedrunTimer.h"
#include "Shared/Speedrun/SmbSpeedrunGame.h"
#include "Shared/Emulator.h"
#include "Shared/EmuSettings.h"
#include "Shared/RewindManager.h"
#include "Shared/MessageManager.h"
#include "Shared/Video/DebugHud.h"
#include "Shared/Video/DrawStringCommand.h"
#include "Utilities/FolderUtilities.h"

SpeedrunTimer::SpeedrunTimer(Emulator* emu)
{
	_emu = emu;

	//List of supported games - add new games here
	_games.push_back(std::make_unique<SmbSpeedrunGame>());
}

void SpeedrunTimer::ResetRun()
{
	auto lock = _lock.AcquireSafe();
	_running = false;
	_finished = false;
	_frames = 0;
	_splits.clear();
	_hasPrev = false;
	_splitDoneInLevel = false;
}

void SpeedrunTimer::DetectGame()
{
	ISpeedrunGame* game = nullptr;
	if(_emu->IsRunning()) {
		for(unique_ptr<ISpeedrunGame>& g : _games) {
			if(g->IsMatch(_emu)) {
				game = g.get();
				break;
			}
		}
	}

	{
		auto lock = _lock.AcquireSafe();
		_game = game;
		_bestRun.clear();
	}

	ResetRun();
	if(_game) {
		LoadBestRun();
	}
}

void SpeedrunTimer::ProcessNotification(ConsoleNotificationType type, void* parameter)
{
	switch(type) {
		case ConsoleNotificationType::GameLoaded:
			DetectGame();
			if(_game && _emu->GetSettings()->GetPreferences().SpeedrunMode) {
				MessageManager::DisplayMessage("Speedrun", _game->GetName());
			}
			break;

		case ConsoleNotificationType::GameReset:
			ResetRun();
			break;

		case ConsoleNotificationType::StateLoaded:
			//Resync with the new state without triggering any event
			_hasPrev = false;
			break;

		case ConsoleNotificationType::EmulationStopped:
			{
				auto lock = _lock.AcquireSafe();
				_game = nullptr;
			}
			ResetRun();
			break;

		default:
			break;
	}
}

void SpeedrunTimer::ProcessFrame()
{
	if(!_game || !_emu->GetSettings()->GetPreferences().SpeedrunMode) {
		return;
	}

	double fps = _emu->GetFps();
	if(fps > 0) {
		_fps = fps;
	}

	SpeedrunSnapshot cur = _game->Read(_emu);
	bool rewinding = _emu->GetRewindManager()->IsRewinding();

	if(_hasPrev && !rewinding) {
		SpeedrunEvent evt = _game->GetEvent(_prev, cur, _running, _splitDoneInLevel);
		switch(evt) {
			case SpeedrunEvent::Start:
				ResetRun();
				{
					auto lock = _lock.AcquireSafe();
					_running = true;
				}
				break;

			case SpeedrunEvent::BackToTitle:
				if(!_finished) {
					ResetRun();
				}
				break;

			case SpeedrunEvent::Split:
			case SpeedrunEvent::SplitWarp:
			{
				auto lock = _lock.AcquireSafe();
				string name = _game->GetLevelName(_prev) + (evt == SpeedrunEvent::SplitWarp ? "w" : "");
				_splits.push_back({ name, _frames });
				_splitDoneInLevel = true;
				break;
			}

			case SpeedrunEvent::Finish:
			{
				bool newRecord = false;
				{
					auto lock = _lock.AcquireSafe();
					_splits.push_back({ _game->GetLevelName(cur), _frames });
					_running = false;
					_finished = true;
				}
				newRecord = SaveBestRunIfFaster();
				MessageManager::DisplayMessage("Speedrun", FormatTime(_frames) + (newRecord ? " - PB!" : ""));
				break;
			}

			case SpeedrunEvent::None:
				break;
		}

		if(_game->IsNewLevel(_prev, cur)) {
			_splitDoneInLevel = false;
		}
	}

	if(_running && !rewinding) {
		auto lock = _lock.AcquireSafe();
		_frames++;
	}

	_prev = cur;
	_hasPrev = true;
}

string SpeedrunTimer::GetBestRunPath()
{
	string folder = FolderUtilities::CombinePath(FolderUtilities::GetHomeFolder(), "Speedrun");
	FolderUtilities::CreateFolder(folder);
	return FolderUtilities::CombinePath(folder, _game->GetId() + "_pb.txt");
}

void SpeedrunTimer::LoadBestRun()
{
	vector<SpeedrunSplit> best;
	std::ifstream file(GetBestRunPath());
	string name;
	uint32_t frames;
	while(file >> name >> frames) {
		best.push_back({ name, frames });
	}

	auto lock = _lock.AcquireSafe();
	_bestRun = best;
}

bool SpeedrunTimer::SaveBestRunIfFaster()
{
	vector<SpeedrunSplit> splits;
	{
		auto lock = _lock.AcquireSafe();
		if(!_bestRun.empty() && _bestRun.back().Frames <= _frames) {
			return false;
		}
		_bestRun = _splits;
		splits = _splits;
	}

	std::ofstream file(GetBestRunPath(), std::ios::out | std::ios::trunc);
	for(SpeedrunSplit& split : splits) {
		file << split.Name << " " << split.Frames << "\n";
	}
	return true;
}

string SpeedrunTimer::FormatTime(uint32_t frames) const
{
	double totalSeconds = frames / _fps;
	uint32_t hours = (uint32_t)(totalSeconds / 3600);
	uint32_t minutes = (uint32_t)(totalSeconds / 60) % 60;
	double seconds = std::fmod(totalSeconds, 60.0);

	std::stringstream ss;
	ss << std::fixed << std::setprecision(2);
	if(hours > 0) {
		ss << hours << ":" << std::setw(2) << std::setfill('0') << minutes << ":";
	} else {
		ss << minutes << ":";
	}
	ss << std::setw(5) << std::setfill('0') << seconds;
	return ss.str();
}

string SpeedrunTimer::FormatDelta(int32_t frames) const
{
	std::stringstream ss;
	ss << (frames <= 0 ? "-" : "+") << std::fixed << std::setprecision(2) << (std::abs(frames) / _fps);
	return ss.str();
}

void SpeedrunTimer::Draw(DebugHud* hud, uint32_t screenWidth, uint32_t screenHeight) const
{
	auto lock = _lock.AcquireSafe();
	if(!_game || !_emu->GetSettings()->GetPreferences().SpeedrunMode) {
		return;
	}

	constexpr int maxVisibleSplits = 4;
	constexpr int lineHeight = 10;
	constexpr int boxWidth = 100;
	constexpr uint32_t white = 0xFFFFFF;
	constexpr uint32_t gray = 0xA0A0A0;
	constexpr uint32_t green = 0x40FF40;
	constexpr uint32_t red = 0xFF5050;
	constexpr uint32_t gold = 0xFFD040;
	constexpr uint32_t transparent = 0xFF000000;

	int visibleSplits = std::min((int)_splits.size(), maxVisibleSplits);
	int boxHeight = 4 + (visibleSplits + 1) * lineHeight;
	int x = (int)screenWidth - boxWidth - 4;
	int y = (int)screenHeight - boxHeight - 4;

	hud->DrawRectangle(x, y, boxWidth, boxHeight, 0x60000000, true, 1);

	int firstSplit = (int)_splits.size() - visibleSplits;
	for(int i = firstSplit; i < (int)_splits.size(); i++) {
		const SpeedrunSplit& split = _splits[i];
		int lineY = y + 2 + (i - firstSplit) * lineHeight;

		string value = FormatTime(split.Frames);
		uint32_t color = white;
		if(i < (int)_bestRun.size()) {
			int32_t delta = (int32_t)split.Frames - (int32_t)_bestRun[i].Frames;
			value = FormatDelta(delta);
			color = delta <= 0 ? green : red;
		}
		hud->DrawString(x + 3, lineY, split.Name, gray, transparent, 1, -1, 0, true);
		hud->DrawString(x + 40, lineY, value, color, transparent, 1, -1, 0, true);
	}

	uint32_t timerColor = _finished ? gold : (_running ? white : gray);
	string timer = FormatTime(_frames);
	if(!_running && !_finished) {
		timer = "Ready " + timer;
	}
	hud->DrawString(x + 3, y + 2 + visibleSplits * lineHeight, timer, timerColor, transparent, 1, -1, 0, true);
}
