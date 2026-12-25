using Avalonia;
using Avalonia.Media;
using Mesen.Config;
using Mesen.Interop;
using Mesen.Utilities;
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Mesen.Controls
{
	/// <summary>
	/// The Legend of Zelda (NES/Famicom/Famicom Disk System): shows the content of the game's inventory screen.
	/// RAM addresses: https://datacrystal.tcrf.net/wiki/The_Legend_of_Zelda:RAM_map
	/// </summary>
	public class ZeldaPanel : GamePanelContent
	{
		//Zero page
		private const int Level = 0x10; //0 = overworld, 1-9 = dungeons
		private const int SaveSlot = 0x16;
		private const int GameMode = 0x12; //0 = title, 1 = file selection, 14 = name registration, 15 = elimination mode

		private const int PlayMode = 5;
		private const int DeathCount = 0x630; //1 byte per save slot
		private const int SaveSlotCount = 3;

		//Inventory (relative to InventoryStart)
		private const int InventoryStart = 0x656;
		private const int SelectedItem = 0x656 - InventoryStart;
		private const int Sword = 0x657 - InventoryStart;
		private const int Bombs = 0x658 - InventoryStart;
		private const int Arrows = 0x659 - InventoryStart;
		private const int Bow = 0x65A - InventoryStart;
		private const int Candle = 0x65B - InventoryStart;
		private const int Flute = 0x65C - InventoryStart;
		private const int Food = 0x65D - InventoryStart;
		private const int Potion = 0x65E - InventoryStart;
		private const int Rod = 0x65F - InventoryStart;
		private const int Raft = 0x660 - InventoryStart;
		private const int Book = 0x661 - InventoryStart;
		private const int Ring = 0x662 - InventoryStart;
		private const int Ladder = 0x663 - InventoryStart;
		private const int MagicalKey = 0x664 - InventoryStart;
		private const int Bracelet = 0x665 - InventoryStart;
		private const int Letter = 0x666 - InventoryStart;
		private const int Compass = 0x667 - InventoryStart; //1 bit per dungeon
		private const int Map = 0x668 - InventoryStart; //1 bit per dungeon
		private const int Compass9 = 0x669 - InventoryStart;
		private const int Map9 = 0x66A - InventoryStart;
		private const int Clock = 0x66C - InventoryStart; //Only active in the current room
		private const int Rupees = 0x66D - InventoryStart;
		private const int Keys = 0x66E - InventoryStart;
		private const int Hearts = 0x66F - InventoryStart; //Upper 4 bits: containers - 1, lower 4 bits: full hearts
		private const int PartialHeart = 0x670 - InventoryStart; //0: empty, 1-127: half, 128-255: full
		private const int Triforce = 0x671 - InventoryStart; //1 bit per piece
		private const int WoodenBoomerang = 0x674 - InventoryStart;
		private const int MagicalBoomerang = 0x675 - InventoryStart;
		private const int MagicalShield = 0x676 - InventoryStart;
		private const int MaxBombs = 0x67C - InventoryStart;
		private const int InventorySize = 0x67D - InventoryStart;

		private static readonly IBrush GoldBrush = Solid(0xFFF0B030);
		private static readonly IBrush DisabledDetailBrush = Solid(0xFF26262B);

		private static readonly IBrush DisabledHeartBrush = Solid(0xFF46464E);
		private static readonly IBrush[] DisabledSpriteColors = { DisabledBrush, DisabledDetailBrush, Solid(0xFF3C3C44) };

		//Sprites used by the game, their number is the tile's index in the first half of the video memory
		//Tiles: https://computerarcheology.com/NES/Zelda/Bank2.html
		//Palettes: https://datacrystal.tcrf.net/wiki/The_Legend_of_Zelda/Items_palette_assignments
		private const int SwordTile = 0x20;
		private const int MagicalSwordTile = 0x48;
		private const int FoodTile = 0x22;
		private const int FluteTile = 0x24;
		private const int CandleTile = 0x26;
		private const int ArrowTile = 0x28;
		private const int BowTile = 0x2A;
		private const int MagicalKeyTile = 0x2C;
		private const int KeyTile = 0x2E;
		private const int SwordBeamTile = 0x30; //Top left part of the sword beam's explosion
		private const int RupeeTile = 0x32;
		private const int LinkLeftTile = 0x58;
		private const int LinkRightTile = 0x0A;
		private const int BombTile = 0x34;
		private const int BoomerangTile = 0x36;
		private const int PotionTile = 0x40;
		private const int BookTile = 0x42;
		private const int RingTile = 0x46;
		private const int RodTile = 0x4A;
		private const int LetterTile = 0x4C; //Also used for the map
		private const int BraceletTile = 0x4E;
		private const int ShieldTile = 0x56;
		private const int ClockTile = 0x66;
		private const int CompassTile = 0x6A;
		private const int RaftTile = 0x6C;
		private const int LadderTile = 0x76;
		private const int FirstWideTile = 0x62; //The next sprites only contain the left half of the picture
		private const int TriforceTile = 0x6E;
		private const int TileCount = 0x78;

		//Colors of the sprite palettes (4 bytes each): the first one changes with the rings, the last one with the dungeon
		private byte[] _palette = { 0x0F, 0x29, 0x27, 0x17, 0x0F, 0x02, 0x22, 0x30, 0x0F, 0x16, 0x27, 0x30, 0x0F, 0x0F, 0x1C, 0x16 };
		private byte[] _tiles = new byte[TileCount * 16];
		private IBrush[][] _colors = Array.Empty<IBrush[]>();
		private readonly Dictionary<int, NesSprite> _sprites = new();
		private NesSprite? _link;

		//Background colors of the dungeon
		private const int DungeonPalette = 0x08;
		private static readonly int[] DefaultMapColors = { 0x27, 0x17 };
		private int[] _mapColors = DefaultMapColors;
		private byte[] _dungeonPalette = new byte[4];
		private int _dungeonPaletteCount;
		private double _dungeonBrightness;

		//Sprites flash by using each palette in turn, like in the game
		private const int FlashInterval = 66;
		private int _flashPalette;

		private readonly ZeldaDungeonMap _dungeonMap = new();
		private byte[] _inventory = new byte[InventorySize];
		private int _level;
		private int _deaths;

		public override double Height => 800;

		public static bool IsMatch(RomInfo romInfo)
		{
			if(romInfo.ConsoleType != ConsoleType.Nes) {
				return false;
			}

			string name = Path.GetFileNameWithoutExtension(((ResourcePath)romInfo.RomPath).FileName).ToLowerInvariant();
			string[] otherGames = { "zelda ii", "zelda 2", "zelda2", "zelda - ii", "adventure of link", "link no bouken" };
			return name.Contains("zelda") && !otherGames.Any(name.Contains);
		}

		public override bool IsAnimating => Has(Clock);

		private bool IsFullLife => (_inventory[Hearts] & 0x0F) == (_inventory[Hearts] >> 4) && _inventory[PartialHeart] >= 0x80;

		public override bool Update(out bool changed)
		{
			changed = false;

			byte[] zeroPage = new byte[SaveSlot + 1];
			byte[] inventory = new byte[InventorySize];
			if(!EmuApi.ReadConsoleMemory(MemoryType.NesInternalRam, 0, zeroPage, (uint)zeroPage.Length) ||
				!EmuApi.ReadConsoleMemory(MemoryType.NesInternalRam, InventoryStart, inventory, (uint)inventory.Length)) {
				return false;
			}

			int level = zeroPage[Level];
			if(zeroPage[GameMode] is 0 or 1 or 14 or 15 || level > 9 || !IsValid(inventory)) {
				return false;
			}

			changed = UpdateGraphics(zeroPage[GameMode] == PlayMode);
			changed |= UpdateMapColors(level, zeroPage[GameMode] == PlayMode);
			changed |= _dungeonMap.Update(level, zeroPage[GameMode] == PlayMode, GetDungeonItems(inventory, level).HasMap);
			byte[] deaths = new byte[SaveSlotCount];
			EmuApi.ReadConsoleMemory(MemoryType.NesInternalRam, DeathCount, deaths, SaveSlotCount);
			int deathCount = zeroPage[SaveSlot] < SaveSlotCount ? deaths[zeroPage[SaveSlot]] : 0;
			changed |= deathCount != _deaths;
			_deaths = deathCount;

			changed |= level != _level || !inventory.AsSpan().SequenceEqual(_inventory);
			_level = level;
			_inventory = inventory;
			if(IsFullLife && Has(Sword)) {
				//The sword's sparks are always moving
				_flashPalette = (_flashPalette + 1) % 4;
				changed = true;
			}
			return true;
		}

		/// <summary>Reads the pictures and colors of the items from the video memory</summary>
		private bool UpdateGraphics(bool isPlaying)
		{
			bool changed = false;
			byte[] tiles = new byte[_tiles.Length];
			if(EmuApi.ReadConsoleMemory(MemoryType.NesChrRam, 0, tiles, (uint)tiles.Length) && !tiles.AsSpan().SequenceEqual(_tiles)) {
				_tiles = tiles;
				_sprites.Clear();
				_link = null;
				changed = true;
			}

			//Colors can be different during transitions
			byte[] palette = new byte[_palette.Length];
			if(isPlaying && EmuApi.ReadConsoleMemory(MemoryType.NesPaletteRam, 0x10, palette, (uint)palette.Length) && !palette.AsSpan().SequenceEqual(_palette)) {
				_palette = palette;
				_colors = Array.Empty<IBrush[]>();
				changed = true;
			}

			if(_colors.Length == 0) {
				_colors = Enumerable.Range(0, 4).Select(i => _palette.Skip(i * 4 + 1).Take(3).Select(c => NesSprite.GetBrush(c)).ToArray()).ToArray();
			}
			return changed;
		}

		/// <summary>The map uses the colors of the walls of the current dungeon</summary>
		private bool UpdateMapColors(int level, bool isPlaying)
		{
			if(level != _level) {
				_mapColors = DefaultMapColors;
				_dungeonBrightness = 0;
				_dungeonPaletteCount = 0;
			}

			byte[] palette = new byte[4];
			if(level == 0 || !isPlaying || !EmuApi.ReadConsoleMemory(MemoryType.NesPaletteRam, DungeonPalette, palette, (uint)palette.Length)) {
				return false;
			}

			//Ignore the colors used during transitions
			_dungeonPaletteCount = palette.AsSpan().SequenceEqual(_dungeonPalette) ? _dungeonPaletteCount + 1 : 0;
			_dungeonPalette = palette;
			double brightness = palette.Skip(1).Sum(GetBrightness);
			if(_dungeonPaletteCount < 5 || brightness <= _dungeonBrightness) {
				//Dark rooms use darker colors, keep the normal ones
				return false;
			}

			_dungeonBrightness = brightness;
			int[] colors = palette.Skip(1).Select(c => (int)c).OrderBy(c => GetBrightness((byte)c)).ToArray();
			_mapColors = new[] { colors[1], colors[2] };
			return true;
		}

		private static double GetBrightness(byte color)
		{
			UInt32 rgb = ConfigManager.Config.Nes.UserPalette[color & 0x3F];
			return ((rgb >> 16) & 0xFF) * 0.3 + ((rgb >> 8) & 0xFF) * 0.59 + (rgb & 0xFF) * 0.11;
		}

		/// <summary>Avoids displaying random data if the memory is not used in the same way (e.g: hacks, other games)</summary>
		private static bool IsValid(byte[] data)
		{
			int containers = data[Hearts] >> 4;
			return (
				containers >= 2 && (data[Hearts] & 0x0F) <= containers &&
				data[MaxBombs] is >= 8 and <= 16 && data[Bombs] <= data[MaxBombs] &&
				data[SelectedItem] <= 15 && data[Sword] <= 3 && data[Arrows] <= 2 && data[Bow] <= 1 &&
				data[Candle] <= 2 && data[Potion] <= 2 && data[Ring] <= 2 && data[Letter] <= 2
			);
		}

		private bool Has(int item) => _inventory[item] != 0;

		public override void DrawLeft(DrawingContext context)
		{
			byte[] items = _inventory;
			int selected = items[SelectedItem];

			DrawStatus(context);

			//Equipped items
			DrawText(context, "B", 72, 146, 16, WhiteBrush);
			DrawText(context, "A", 168, 146, 16, WhiteBrush);
			DrawSlot(context, new Rect(36, 170, 72, 72), true);
			DrawSlot(context, new Rect(132, 170, 72, 72), true);
			DrawSelectedItem(context, new Rect(40, 174, 64, 64));
			if(IsFullLife && Has(Sword)) {
				DrawSwordBeam(context, new Rect(132, 170, 72, 72).Deflate(4));
			}
			DrawItem(context, new Rect(136, 174, 64, 64), Has(Sword), items[Sword] == 3 ? MagicalSwordTile : SwordTile, items[Sword] - 1, true);

			DrawText(context, MiniNesText.GameItems, Width / 2, 264, 16, RedBrush);
			for(int i = 0; i < 9; i++) {
				Rect slot = GetItemSlot(i, 294);
				DrawSlot(context, slot, i switch {
					0 => selected == 0 && (Has(WoodenBoomerang) || Has(MagicalBoomerang)),
					1 => selected == 1 && Has(Bombs),
					2 => selected == 2 && Has(Arrows) && Has(Bow),
					3 => selected == 4 && Has(Candle),
					4 => selected == 5 && Has(Flute),
					5 => selected == 6 && Has(Food),
					6 => selected == 7 && Has(Potion),
					7 => selected == 8 && Has(Rod),
					_ => selected == 15 && Has(Letter)
				});
				DrawItem(context, i, slot.Deflate(4));
			}

			if(Has(Bombs)) {
				Rect slot = GetItemSlot(1, 294);
				string count = items[Bombs].ToString();
				DrawText(context, count, slot.Right - 4 - count.Length * 6, slot.Bottom - 15, 12, WhiteBrush);
			}

			DrawDungeon(context, 550);
		}

		public override void DrawRight(DrawingContext context)
		{
			byte[] items = _inventory;

			//Rupees, keys and bombs
			DrawCounter(context, 0, RupeeTile, 2, items[Rupees].ToString());
			DrawCounter(context, 1, KeyTile, 2, KeyCount);
			DrawCounter(context, 2, BombTile, 1, items[Bombs].ToString());

			DrawText(context, MiniNesText.GameEquipment, Width / 2, 146, 16, RedBrush);
			(int Item, int Tile, int Palette)[] equipment = {
				(Raft, RaftTile, 0),
				(Book, BookTile, 2),
				(Ring, RingTile, items[Ring]),
				(Ladder, LadderTile, 0),
				(MagicalKey, MagicalKeyTile, 2),
				(Bracelet, BraceletTile, 2),
				(MagicalShield, ShieldTile, 0),
				(Clock, ClockTile, 2)
			};
			for(int i = 0; i < equipment.Length; i++) {
				Rect slot = GetItemSlot(i, 178);
				if(i >= 6) {
					//Center the last row
					slot = slot.Translate(new Avalonia.Vector(36, 0));
				}
				DrawSlot(context, slot, equipment[i].Item == Clock && Has(Clock));
				DrawItem(context, slot.Deflate(4), Has(equipment[i].Item), equipment[i].Tile, equipment[i].Palette);
			}

			DrawTriforce(context, 432);

			//Map and compass of the current dungeon, and keys
			(bool hasMap, bool hasCompass) = GetDungeonItems(_inventory, _level);
			Rect map = new(36, 630, 72, 72);
			Rect compass = new(132, 630, 72, 72);
			Rect key = new(36, 718, 168, 72);
			DrawSlot(context, map, false);
			DrawSlot(context, compass, false);
			DrawSlot(context, key, false);
			DrawItem(context, map.Deflate(4), hasMap, LetterTile, 2);
			DrawItem(context, compass.Deflate(4), hasCompass, CompassTile, 2);
			DrawItem(context, key.WithWidth(72).Deflate(4), true, KeyTile, 2);
			DrawText(context, "x" + KeyCount, key.X + 112, key.Center.Y - 12, 24, WhiteBrush);
		}

		/// <summary>The game also shows the letter A when the magical key was found</summary>
		private string KeyCount => Has(MagicalKey) ? "A" : _inventory[Keys].ToString();

		private void DrawCounter(DrawingContext context, int index, int tile, int palette, string count)
		{
			Rect slot = new(12 + index * 74, 8, 68, 112);
			DrawSlot(context, slot, false);
			DrawItem(context, slot.WithHeight(76).Deflate(4), true, tile, palette);
			DrawText(context, count, slot.Center.X, slot.Bottom - 30, 18, WhiteBrush);
		}

		/// <summary>Link flashes while the clock is active</summary>
		private IBrush[] GetLinkColors()
		{
			return _colors[Has(Clock) ? (int)(Environment.TickCount64 / FlashInterval % 4) : 0];
		}

		/// <summary>The sword can be thrown when all hearts are full: shows the 4 parts of its explosion around it</summary>
		private void DrawSwordBeam(DrawingContext context, Rect area)
		{
			NesSprite spark = GetSprite(SwordBeamTile);
			Rect corner = new(spark.GetContentSize(1.4));
			for(int i = 0; i < 4; i++) {
				bool right = (i & 1) != 0;
				bool bottom = (i & 2) != 0;
				Matrix transform = Matrix.CreateScale(right ? -1 : 1, bottom ? -1 : 1) * Matrix.CreateTranslation(right ? area.Right : area.X, bottom ? area.Bottom : area.Y);
				using(context.PushTransform(transform)) {
					spark.DrawContent(context, corner, _colors[_flashPalette]);
				}
			}
		}

		private NesSprite GetLink()
		{
			return _link ??= new NesSprite(_tiles, LinkLeftTile * 16, LinkRightTile * 16);
		}

		/// <summary>Link, the number of deaths and the hearts</summary>
		private void DrawStatus(DrawingContext context)
		{
			NesSprite link = GetLink();
			link.Draw(context, new Rect(20, 4, 76, 64), GetLinkColors());
			DrawText(context, MiniNesText.GameDeaths, 164, 14, 16, RedBrush);
			DrawText(context, _deaths.ToString(), 164, 40, 24, WhiteBrush);

			int containers = (_inventory[Hearts] >> 4) + 1;
			int fullHearts = _inventory[Hearts] & 0x0F;
			IBrush red = NesSprite.GetBrush(0x16);
			for(int i = 0; i < containers; i++) {
				Rect area = new(14 + (i % 8) * 27, 82 + (i / 8) * 27, 24, 24);
				GamePanelIcon.Heart.Draw(context, area, DisabledHeartBrush, red, red);

				//Lower 4 bits: number of full hearts, the next one is given by the other byte
				int partial = i < fullHearts ? 0xFF : (i == fullHearts ? _inventory[PartialHeart] : 0);
				if(partial > 0) {
					using(context.PushClip(partial >= 0x80 ? area : area.WithWidth(area.Width / 2))) {
						GamePanelIcon.Heart.Draw(context, area, red, red, red);
					}
				}
			}
		}

		private void DrawTriforce(DrawingContext context, double y)
		{
			DrawText(context, "TRIFORCE", Width / 2, y, 16, RedBrush);
			for(int i = 0; i < 8; i++) {
				//4 pieces per row, with the number of the dungeon that contains the piece
				Point top = new(39 + (i % 4) * 54, y + 32 + (i / 4) * 84);
				bool found = (_inventory[Triforce] & (1 << i)) != 0;
				StreamGeometry triangle = new();
				using(StreamGeometryContext geometry = triangle.Open()) {
					geometry.BeginFigure(top, true);
					geometry.LineTo(top + new Point(23, 42));
					geometry.LineTo(top + new Point(-23, 42));
					geometry.EndFigure(true);
				}
				context.DrawGeometry(found ? GoldBrush : DisabledBrush, null, triangle);
				DrawText(context, (i + 1).ToString(), top.X, top.Y + 52, 12, found ? WhiteBrush : GrayBrush);
			}
		}

		private void DrawDungeon(DrawingContext context, double y)
		{
			(bool hasMap, bool hasCompass) = GetDungeonItems(_inventory, _level);
			DrawText(context, _level == 0 ? "HYRULE" : MiniNesText.GameDungeon(_level), Width / 2, y, 16, RedBrush);
			Rect area = new(12, y + 34, 216, 176);
			context.DrawRectangle(DisabledBrush, null, area.Inflate(4), 4, 4);
			_dungeonMap.Draw(context, area, hasMap, hasCompass, _mapColors,
				cell => GetLink().Draw(context, cell, GetLinkColors(), Brushes.Black),
				cell => GetSprite(TriforceTile).Draw(context, cell, _colors[2], Brushes.White, true)
			);
		}

		private static (bool HasMap, bool HasCompass) GetDungeonItems(byte[] inventory, int level)
		{
			int mask = level is > 0 and < 9 ? 1 << (level - 1) : 0xFF;
			return (
				level > 0 && (inventory[level < 9 ? Map : Map9] & mask) != 0,
				level > 0 && (inventory[level < 9 ? Compass : Compass9] & mask) != 0
			);
		}

		private void DrawSelectedItem(DrawingContext context, Rect area)
		{
			int? index = _inventory[SelectedItem] switch {
				0 => Has(WoodenBoomerang) || Has(MagicalBoomerang) ? 0 : null,
				1 => Has(Bombs) ? 1 : null,
				2 => Has(Arrows) && Has(Bow) ? 2 : null,
				4 => Has(Candle) ? 3 : null,
				5 => Has(Flute) ? 4 : null,
				6 => Has(Food) ? 5 : null,
				7 => Has(Potion) ? 6 : null,
				8 => Has(Rod) ? 7 : null,
				15 => Has(Letter) ? 8 : null,
				_ => null
			};
			if(index != null) {
				DrawItem(context, index.Value, area);
			}
		}

		private void DrawItem(DrawingContext context, int index, Rect area)
		{
			switch(index) {
				case 0: DrawItem(context, area, Has(WoodenBoomerang) || Has(MagicalBoomerang), BoomerangTile, Has(MagicalBoomerang) ? 1 : 0); break;
				case 1: DrawItem(context, area, Has(Bombs), BombTile, 1); break;
				case 2:
					//The arrow and the bow are next to each other, like in the game's menu
					Avalonia.Vector offset = new(area.Width * 0.2, 0);
					DrawItem(context, area.Translate(-offset), Has(Arrows), ArrowTile, _inventory[Arrows] - 1);
					DrawItem(context, area.Translate(offset), Has(Bow), BowTile, 0);
					break;
				case 3: DrawItem(context, area, Has(Candle), CandleTile, _inventory[Candle]); break;
				case 4: DrawItem(context, area, Has(Flute), FluteTile, 2); break;
				case 5: DrawItem(context, area, Has(Food), FoodTile, 2); break;
				case 6: DrawItem(context, area, Has(Potion), PotionTile, _inventory[Potion]); break;
				case 7: DrawItem(context, area, Has(Rod), RodTile, 1); break;
				case 8: DrawItem(context, area, Has(Letter), LetterTile, 1); break;
			}
		}

		/// <summary>Items and equipment are displayed on 3 columns</summary>
		private static Rect GetItemSlot(int index, double top)
		{
			return new Rect(18 + (index % 3) * 72, top + (index / 3) * 80, 60, 66);
		}

		private static void DrawSlot(DrawingContext context, Rect area, bool highlighted)
		{
			context.DrawRectangle(highlighted ? RedBrush : DisabledBrush, null, area.Inflate(4), 8, 8);
			context.DrawRectangle(SlotBrush, null, area, 5, 5);
		}

		private NesSprite GetSprite(int tile)
		{
			if(!_sprites.TryGetValue(tile, out NesSprite? sprite)) {
				_sprites[tile] = sprite = new NesSprite(_tiles, tile * 16, tile >= FirstWideTile);
			}
			return sprite;
		}

		private void DrawItem(DrawingContext context, Rect area, bool enabled, int tile, int palette, bool centerContent = false)
		{
			//Items that were not found yet are shown as a dark silhouette
			GetSprite(tile).Draw(context, area, enabled ? _colors[Math.Clamp(palette, 0, 2)] : DisabledSpriteColors, null, centerContent);
		}
	}
}
