using Avalonia;
using Avalonia.Media;
using Avalonia.Media.Imaging;
using Avalonia.Platform;
using Mesen.Config;
using Mesen.Interop;
using Mesen.Utilities;
using System;
using System.IO;
using System.Linq;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;

namespace Mesen.Controls
{
	/// <summary>
	/// Super Mario Bros. 3 (NES): shows the world map, the worlds that were completed, the boss and the number of deaths.
	/// RAM addresses: https://datacrystal.tcrf.net/wiki/Super_Mario_Bros._3/RAM_map
	/// </summary>
	public class Smb3Panel : GamePanelContent
	{
		private const int Tileset = 0x70A; //0 = world map, other values = levels
		private const int World = 0x727; //0-7 = worlds 1-8, 8 = warp zone
		private const int Lives = 0x736; //Mario, Luigi (0xFF after losing the last life)
		private const int MapCompletion = 0x1D00; //Work RAM ($7D00), 64 bytes per player, 1 bit per location

		private const int FrameWidth = 256;
		private const int FrameHeight = 240;

		//Part of the picture that contains the map (without the status bar)
		private const int MapTop = 24;
		private const int MapBottom = 194;

		private static readonly IBrush GreenBrush = Solid(0xFF43B049);
		private static readonly IBrush YellowBrush = Solid(0xFFF0B030);
		private static readonly IBrush SnoutBrush = Solid(0xFFFBE3B5);
		private static readonly IBrush BlackBrush = Solid(0xFF101012);
		private static readonly IBrush MouthBrush = Solid(0xFF8C1A1A);

		private readonly byte[] _ram = new byte[0x800];
		private readonly byte[] _completion = new byte[0x80];
		private readonly int[] _lives = { -1, -1 };
		private readonly UInt32[] _frame = new UInt32[FrameWidth * FrameHeight];

		private WriteableBitmap? _map;
		private int _world = -1;
		private int _completedCount;
		private int _mapPollCount;
		private bool _wasTitleScreen;

		public override double Height => 940;

		public static bool IsMatch(RomInfo romInfo)
		{
			if(romInfo.ConsoleType != ConsoleType.Nes) {
				return false;
			}

			string name = Path.GetFileNameWithoutExtension(((ResourcePath)romInfo.RomPath).FileName).ToLowerInvariant();
			name = Regex.Replace(name, "[^a-z0-9(]", "");
			return Regex.IsMatch(name, "(supermariobros|supermariobrothers|supermario|^smb)(3|iii)");
		}

		public override bool Update(out bool changed)
		{
			changed = false;
			if(!EmuApi.ReadConsoleMemory(MemoryType.NesInternalRam, 0, _ram, (uint)_ram.Length)) {
				return false;
			}

			//Work RAM is considered to be save RAM for some roms, depending on their header
			if(!EmuApi.ReadConsoleMemory(MemoryType.NesWorkRam, MapCompletion, _completion, (uint)_completion.Length) &&
				!EmuApi.ReadConsoleMemory(MemoryType.NesSaveRam, MapCompletion, _completion, (uint)_completion.Length)) {
				return false;
			}

			int world = _ram[World];
			int[] lives = { _ram[Lives], _ram[Lives + 1] };
			if(world > 8 || lives.Any(l => l > 99 && l != 0xFF)) {
				return false;
			}

			int completedCount = 0;
			for(int i = 0; i < 0x40; i++) {
				completedCount += BitOperations.PopCount((uint)(_completion[i] | _completion[i + 0x40]));
			}

			if(lives[0] == 0 && lives[1] == 0 && world == 0 && completedCount == 0) {
				//Lives are only initialized once a game is started
				_wasTitleScreen = true;
				_mapPollCount = 0;
				return false;
			}

			PreferencesConfig cfg = ConfigManager.Config.Preferences;
			if(_wasTitleScreen) {
				_wasTitleScreen = false;
				if(world == 0 && completedCount == 0) {
					//New game
					cfg.MiniNesSmb3Worlds = 0;
					cfg.MiniNesSmb3MarioDeaths = 0;
					cfg.MiniNesSmb3LuigiDeaths = 0;
					changed = true;
				}
			} else {
				if(LostLife(_lives[0], lives[0])) {
					cfg.MiniNesSmb3MarioDeaths++;
					changed = true;
				}
				if(LostLife(_lives[1], lives[1])) {
					cfg.MiniNesSmb3LuigiDeaths++;
					changed = true;
				}
				if(_world >= 0 && _world < 7 && world == _world + 1) {
					//Whistles always go through the warp zone, moving to the next world means the boss was defeated
					cfg.MiniNesSmb3Worlds |= 1u << _world;
				}
			}

			changed |= world != _world || completedCount != _completedCount;
			_world = world;
			_completedCount = completedCount;
			_lives[0] = lives[0];
			_lives[1] = lives[1];
			changed |= UpdateMap();
			return true;
		}

		private static bool LostLife(int previous, int current)
		{
			return previous >= 0 && (current == previous - 1 || (previous == 0 && current == 0xFF));
		}

		/// <summary>Updates the picture of the map while it is on the screen, the last picture is kept during levels</summary>
		private bool UpdateMap()
		{
			//Wait until the map has replaced the previous screen
			_mapPollCount = _ram[Tileset] == 0 ? _mapPollCount + 1 : 0;
			if(!EmuApi.GetFrameThumbnail(_frame, FrameWidth, FrameHeight) || _mapPollCount < 8) {
				return false;
			}

			int visiblePixels = _frame.Count(c => (c & 0xFFFFFF) != 0);
			if(visiblePixels < _frame.Length / 3) {
				//Transition between 2 screens
				return false;
			}

			_map ??= new WriteableBitmap(new PixelSize(FrameWidth, FrameHeight), new Avalonia.Vector(96, 96), PixelFormat.Bgra8888, AlphaFormat.Opaque);
			using(ILockedFramebuffer buffer = _map.Lock()) {
				for(int y = 0; y < FrameHeight; y++) {
					Marshal.Copy((int[])(object)_frame, y * FrameWidth, buffer.Address + y * buffer.RowBytes, FrameWidth);
				}
			}
			return true;
		}

		public override void DrawLeft(DrawingContext context)
		{
			DrawText(context, _world == 8 ? MiniNesText.GameWarpZone : MiniNesText.GameWorld(_world + 1), Width / 2, 28, 20, RedBrush);

			//The picture has the same proportions as the game (4:3)
			Rect map = new(8, 66, Width - 16, (Width - 16) * 0.75 * (MapBottom - MapTop) / FrameHeight);
			context.DrawRectangle(DisabledBrush, null, map.Inflate(4), 4, 4);
			context.FillRectangle(SlotBrush, map);
			if(_map != null) {
				OverscanConfig overscan = ConfigManager.Config.Nes.NtscOverscan;
				double visibleHeight = FrameHeight - overscan.Top - overscan.Bottom;
				double top = Math.Max(0, (MapTop - overscan.Top) / visibleHeight * FrameHeight);
				double bottom = Math.Min(FrameHeight, (MapBottom - overscan.Top) / visibleHeight * FrameHeight);
				using(context.PushRenderOptions(new RenderOptions() { BitmapInterpolationMode = BitmapInterpolationMode.HighQuality })) {
					context.DrawImage(_map, new Rect(0, top, FrameWidth, bottom - top), map);
				}
			}
			DrawText(context, MiniNesText.GameCompleted(_completedCount), Width / 2, map.Bottom + 22, 12, WhiteBrush);

			double y = map.Bottom + 80;
			DrawText(context, MiniNesText.GameWorlds, Width / 2, y, 16, RedBrush);
			for(int i = 0; i < 8; i++) {
				bool isCurrent = i == _world;
				bool isCompleted = (ConfigManager.Config.Preferences.MiniNesSmb3Worlds & (1u << i)) != 0;
				DrawCheckRow(context, new Rect(24, y + 36 + i * 62, Width - 48, 50), MiniNesText.GameWorld(i + 1), 14, isCurrent, isCompleted);
			}
		}

		public override void DrawRight(DrawingContext context)
		{
			DrawText(context, "BOSS", Width / 2, 28, 20, RedBrush);
			Rect frame = new(20, 70, Width - 40, Width - 40);
			context.DrawRectangle(RedBrush, null, frame.Inflate(4), 8, 8);
			context.DrawRectangle(SlotBrush, null, frame, 5, 5);
			if(_world < 8) {
				DrawBoss(context, _world, frame.Deflate(20));
				DrawText(context, BossNames[_world], Width / 2, frame.Bottom + 24, 20, WhiteBrush);
			} else {
				DrawText(context, "?", frame.Center.X, frame.Center.Y - 32, 64, GrayBrush);
			}

			double y = 420;
			DrawText(context, MiniNesText.GameDeaths, Width / 2, y, 20, RedBrush);
			DrawDeaths(context, "MARIO", RedBrush, ConfigManager.Config.Preferences.MiniNesSmb3MarioDeaths, y + 50);
			DrawDeaths(context, "LUIGI", GreenBrush, ConfigManager.Config.Preferences.MiniNesSmb3LuigiDeaths, y + 210);
		}

		private static void DrawDeaths(DrawingContext context, string name, IBrush brush, UInt32 count, double y)
		{
			Rect area = new(20, y, Width - 40, 130);
			context.DrawRectangle(SlotBrush, null, area, 6, 6);
			context.DrawRectangle(brush, null, area.WithHeight(38), 6, 6);
			DrawText(context, name, Width / 2, y + 11, 16, WhiteBrush);
			GamePanelIcon.Skull.Draw(context, new Rect(area.X + 22, y + 54, 60, 60), WhiteBrush, SlotBrush, WhiteBrush);
			DrawText(context, count.ToString(), area.X + 136, y + 70, 30, WhiteBrush);
		}

		private static readonly string[] BossNames = { "LARRY", "MORTON", "WENDY", "IGGY", "ROY", "LEMMY", "LUDWIG", "BOWSER" };

		//s: skin, S: snout, h/H: hair, w: white, k: black, m: mouth
		private static readonly string[] BossFace = {
			"...ssssssssss...",
			"..ssssssssssss..",
			"..sswwwsswwwss..",
			"..sswkwsswkwss..",
			"..sswkwsswkwss..",
			"..ssSSSSSSSSss..",
			".sSSkSSSSSSkSSs.",
			".sSSSSSSSSSSSSs.",
			"..SmmwmmmmwmmS..",
			"...SSSSSSSSSS..."
		};

		private static readonly string[] SunglassesFace = BossFace.Select((row, i) => i switch {
			2 => "..kkkkkkkkkkkk..",
			3 => "..skkwksskkwks..",
			4 => "..sskkkssskkks..",
			_ => row
		}).ToArray();

		private static readonly (string[] Hair, IBrush Hair1, IBrush Hair2, IBrush Skin)[] Bosses = {
			(new[] { ".......hh.......", "......hhhh......", ".....hhhhhh.....", ".....hhhhhh.....", "......hhhh......", "......hhhh......" }, Solid(0xFF3E8BE8), Solid(0xFF3E8BE8), YellowBrush),
			(new[] { "................", "................", "................", ".......hh.......", ".....hhhhhh.....", "....ssshhsss...." }, WhiteBrush, WhiteBrush, Solid(0xFF8A6A4C)),
			(new[] { "................", "...hh......hh...", "...hhhh..hhhh...", "...hhhhHHhhhh...", "...hhhh..hhhh...", "...hhssssssh...." }, Solid(0xFFF06CA8), Solid(0xFFB82C6C), YellowBrush),
			(new[] { "......h..h......", ".....hh..hh.....", ".....hhhhhh.....", "....hhhhhhhh....", ".....hhhhhh.....", "......hhhh......" }, Solid(0xFF4CC45A), Solid(0xFF4CC45A), YellowBrush),
			(new[] { "................", "................", "................", "................", ".....ssssss.....", "....ssssssss...." }, WhiteBrush, WhiteBrush, Solid(0xFFE88AAE)),
			(new[] { "................", ".......hH.......", "......hhHH......", "....h.hhHH.H....", "....hhhhHHHH....", ".....hhhHHH....." }, Solid(0xFFF0A030), Solid(0xFF3E8BE8), YellowBrush),
			(new[] { "....h..hh..h....", "..h.hhhhhhhh.h..", "..hhhhhhhhhhhh..", ".hhhhhhhhhhhhhh.", ".hhhhhhhhhhhhhh.", "..hhhhsssshhhh.." }, Solid(0xFF2F56C8), Solid(0xFF2F56C8), YellowBrush),
			(new[] { ".H.....hh.....H.", ".HH...hhhh...HH.", ".HHH.hhhhhh.HHH.", "..HHhhhhhhhhHH..", "...hhhhhhhhhh...", "...hhsssssshh..." }, Solid(0xFFE0501C), SnoutBrush, GreenBrush)
		};

		private static readonly GamePanelIcon[] BossIcons = Bosses.Select((boss, i) => new GamePanelIcon(boss.Hair.Concat(i == 4 ? SunglassesFace : BossFace).ToArray())).ToArray();

		private static void DrawBoss(DrawingContext context, int world, Rect area)
		{
			BossIcons[world].Draw(context, area, c => c switch {
				's' => Bosses[world].Skin,
				'S' => SnoutBrush,
				'h' => Bosses[world].Hair1,
				'H' => Bosses[world].Hair2,
				'w' => WhiteBrush,
				'm' => MouthBrush,
				_ => BlackBrush
			});
		}
	}
}
