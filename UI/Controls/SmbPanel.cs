using Avalonia;
using Avalonia.Media;
using Mesen.Config;
using Mesen.Interop;
using Mesen.Utilities;
using System;
using System.IO;
using System.Text.RegularExpressions;

namespace Mesen.Controls
{
	/// <summary>
	/// Super Mario Bros. (NES): shows all levels, and checks them in real time each time a level is completed.
	/// The RAM addresses are the same as the ones used by the speedrun mode (see SmbSpeedrunGame.h)
	/// </summary>
	public class SmbPanel : GamePanelContent
	{
		private const int EngineState = 0x0E; //4 = sliding down the flagpole, 5 = walking to the castle
		private const int LevelNumber = 0x75C; //0-3
		private const int WorldNumber = 0x75F; //0-7
		private const int OperMode = 0x770; //0 = title/demo, 1 = game, 2 = victory (castles), 3 = game over

		private int _world = -1;
		private int _level = -1;
		private int _mode = 0;
		private bool _wasEndOfLevel;

		public override double Height => 940;

		//1 bit per level, saved with the other settings to keep them when resuming a game later
		private static UInt32 CompletedLevels
		{
			get => ConfigManager.Config.Preferences.MiniNesSmbLevels;
			set => ConfigManager.Config.Preferences.MiniNesSmbLevels = value;
		}

		public static bool IsMatch(RomInfo romInfo)
		{
			if(romInfo.ConsoleType != ConsoleType.Nes) {
				return false;
			}

			string name = Path.GetFileNameWithoutExtension(((ResourcePath)romInfo.RomPath).FileName).ToLowerInvariant();
			name = Regex.Replace(name, "[^a-z0-9(]", "");
			return Regex.IsMatch(name, @"(supermariobros|supermariobrothers|^smb)(?!2|3|ii|thelost|lost)") && !name.Contains("duckhunt") && !name.Contains("lostlevels");
		}

		public override bool Update(out bool changed)
		{
			changed = false;

			byte[] ram = new byte[OperMode + 1];
			if(!EmuApi.ReadConsoleMemory(MemoryType.NesInternalRam, 0, ram, (uint)ram.Length)) {
				return false;
			}

			int mode = ram[OperMode];
			int world = ram[WorldNumber];
			int level = ram[LevelNumber];
			if(mode > 3 || world > 7 || level > 3) {
				return false;
			}

			UInt32 completed = CompletedLevels;
			if(_mode == 0 && mode == 1 && world == 0 && level == 0) {
				//New game
				completed = 0;
			}

			bool sameLevel = world == _world && level == _level;
			bool isEndOfLevel = mode == 1 && (ram[EngineState] is 4 or 5);
			bool reachedFlagpole = isEndOfLevel && (ram[EngineState] == 4 || (_wasEndOfLevel && sameLevel));
			bool reachedAxe = mode == 2 && level == 3;
			if(reachedFlagpole || reachedAxe) {
				//The level number changes slightly before the walking state ends, so that state must be seen twice for the same level
				completed |= 1u << (world * 4 + level);
			}

			changed = !sameLevel || mode != _mode || completed != CompletedLevels;
			_world = world;
			_level = level;
			_mode = mode;
			_wasEndOfLevel = isEndOfLevel;
			CompletedLevels = completed;
			return true;
		}

		public override void DrawLeft(DrawingContext context)
		{
			DrawWorlds(context, 0);
		}

		public override void DrawRight(DrawingContext context)
		{
			DrawWorlds(context, 4);
		}

		private void DrawWorlds(DrawingContext context, int firstWorld)
		{
			for(int i = 0; i < 4; i++) {
				int world = firstWorld + i;
				double y = 24 + i * 230;
				DrawText(context, MiniNesText.GameWorld(world + 1), Width / 2, y, 16, RedBrush);

				for(int level = 0; level < 4; level++) {
					bool isCurrent = _mode != 0 && world == _world && level == _level;
					bool isCompleted = (CompletedLevels & (1u << (world * 4 + level))) != 0;

					Rect row = new(24, y + 32 + level * 42, Width - 48, 38);
					DrawCheckRow(context, row, (world + 1) + "-" + (level + 1), 20, isCurrent, isCompleted);
				}
			}
		}
	}
}
