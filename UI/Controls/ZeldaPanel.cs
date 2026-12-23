using Avalonia;
using Avalonia.Media;
using Mesen.Interop;
using Mesen.Utilities;
using System;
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
		private const int GameMode = 0x12; //0 = title, 1 = file selection, 14 = name registration, 15 = elimination mode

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
		private const int Hearts = 0x66F - InventoryStart; //Upper 4 bits: containers - 1, lower 4 bits: full hearts - 1
		private const int Triforce = 0x671 - InventoryStart; //1 bit per piece
		private const int WoodenBoomerang = 0x674 - InventoryStart;
		private const int MagicalBoomerang = 0x675 - InventoryStart;
		private const int MagicalShield = 0x676 - InventoryStart;
		private const int MaxBombs = 0x67C - InventoryStart;
		private const int InventorySize = 0x67D - InventoryStart;

		private static readonly IBrush BrownBrush = Solid(0xFFB8702C);
		private static readonly IBrush DarkBrownBrush = Solid(0xFF7E4A1C);
		private static readonly IBrush BlueBrush = Solid(0xFF4F7FF0);
		private static readonly IBrush LightBlueBrush = Solid(0xFFA9C4FF);
		private static readonly IBrush GreenBrush = Solid(0xFF3FA34D);
		private static readonly IBrush GoldBrush = Solid(0xFFF0B030);
		private static readonly IBrush OrangeBrush = Solid(0xFFF07820);
		private static readonly IBrush DisabledDetailBrush = Solid(0xFF26262B);

		private byte[] _inventory = new byte[InventorySize];
		private int _level;

		public override double Height => 940;

		public static bool IsMatch(RomInfo romInfo)
		{
			if(romInfo.ConsoleType != ConsoleType.Nes) {
				return false;
			}

			string name = Path.GetFileNameWithoutExtension(((ResourcePath)romInfo.RomPath).FileName).ToLowerInvariant();
			string[] otherGames = { "zelda ii", "zelda 2", "zelda2", "zelda - ii", "adventure of link", "link no bouken" };
			return name.Contains("zelda") && !otherGames.Any(name.Contains);
		}

		public override bool Update(out bool changed)
		{
			changed = false;

			byte[] zeroPage = new byte[GameMode + 1];
			byte[] inventory = new byte[InventorySize];
			if(!EmuApi.ReadConsoleMemory(MemoryType.NesInternalRam, 0, zeroPage, (uint)zeroPage.Length) ||
				!EmuApi.ReadConsoleMemory(MemoryType.NesInternalRam, InventoryStart, inventory, (uint)inventory.Length)) {
				return false;
			}

			int level = zeroPage[Level];
			if(zeroPage[GameMode] is 0 or 1 or 14 or 15 || level > 9 || !IsValid(inventory)) {
				return false;
			}

			changed = level != _level || !inventory.AsSpan().SequenceEqual(_inventory);
			_level = level;
			_inventory = inventory;
			return true;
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

			//Equipped items
			DrawText(context, "B", 66, 24, 18, WhiteBrush);
			DrawText(context, "A", 174, 24, 18, WhiteBrush);
			DrawSlot(context, new Rect(20, 50, 92, 92), true);
			DrawSlot(context, new Rect(128, 50, 92, 92), true);
			DrawSelectedItem(context, new Rect(32, 62, 68, 68));
			DrawIcon(context, GamePanelIcon.Sword, new Rect(140, 62, 68, 68), Has(Sword), items[Sword] switch { 1 => BrownBrush, 2 => LightBlueBrush, _ => RedBrush }, items[Sword] == 1 ? DarkBrownBrush : GoldBrush);

			DrawText(context, MiniNesText.GameItems, Width / 2, 176, 16, RedBrush);
			for(int i = 0; i < 10; i++) {
				Rect slot = GetSlot(i, 210);
				DrawSlot(context, slot, i switch {
					0 => selected == 0 && (Has(WoodenBoomerang) || Has(MagicalBoomerang)),
					1 => selected == 1 && Has(Bombs),
					2 or 3 => selected == 2 && Has(Arrows) && Has(Bow),
					4 => selected == 4 && Has(Candle),
					5 => selected == 5 && Has(Flute),
					6 => selected == 6 && Has(Food),
					7 => selected == 7 && Has(Potion),
					8 => selected == 8 && Has(Rod),
					_ => selected == 15 && Has(Letter)
				});
				DrawItem(context, i, slot.Deflate(16));
			}

			if(Has(Bombs)) {
				Rect slot = GetSlot(1, 210);
				string count = items[Bombs].ToString();
				DrawText(context, count, slot.Right - 8 - count.Length * 7, slot.Bottom - 22, 14, WhiteBrush);
			}
		}

		public override void DrawRight(DrawingContext context)
		{
			byte[] items = _inventory;

			DrawText(context, MiniNesText.GameEquipment, Width / 2, 28, 16, RedBrush);
			(GamePanelIcon Icon, bool Enabled, IBrush Main, IBrush Second)[] equipment = {
				(GamePanelIcon.Raft, Has(Raft), BrownBrush, DarkBrownBrush),
				(GamePanelIcon.Book, Has(Book), RedBrush, GoldBrush),
				(GamePanelIcon.Ring, Has(Ring), items[Ring] == 1 ? BlueBrush : RedBrush, GoldBrush),
				(GamePanelIcon.Ladder, Has(Ladder), BrownBrush, BrownBrush),
				(GamePanelIcon.Key, Has(MagicalKey), GoldBrush, GoldBrush),
				(GamePanelIcon.Bracelet, Has(Bracelet), RedBrush, OrangeBrush),
				(GamePanelIcon.Shield, Has(MagicalShield), BrownBrush, RedBrush)
			};
			for(int i = 0; i < equipment.Length; i++) {
				Rect slot = GetSlot(i, 62);
				if(i == equipment.Length - 1) {
					slot = slot.WithX((Width - slot.Width) / 2);
				}
				DrawSlot(context, slot, false);
				DrawIcon(context, equipment[i].Icon, slot.Deflate(16), equipment[i].Enabled, equipment[i].Main, equipment[i].Second);
			}

			DrawTriforce(context, 540);
			DrawDungeon(context, 766);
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
			DrawText(context, _level == 0 ? "HYRULE" : MiniNesText.GameDungeon(_level), Width / 2, y, 16, RedBrush);
			if(_level > 0) {
				int mask = _level < 9 ? 1 << (_level - 1) : 0xFF;
				bool hasMap = (_inventory[_level < 9 ? Map : Map9] & mask) != 0;
				bool hasCompass = (_inventory[_level < 9 ? Compass : Compass9] & mask) != 0;

				Rect map = GetSlot(0, y + 32);
				Rect compass = GetSlot(1, y + 32);
				DrawSlot(context, map, false);
				DrawSlot(context, compass, false);
				DrawIcon(context, GamePanelIcon.Map, map.Deflate(16), hasMap, OrangeBrush, DarkBrownBrush);
				DrawIcon(context, GamePanelIcon.Compass, compass.Deflate(16), hasCompass, BlueBrush, RedBrush);
			}
		}

		private void DrawSelectedItem(DrawingContext context, Rect area)
		{
			int? index = _inventory[SelectedItem] switch {
				0 => Has(WoodenBoomerang) || Has(MagicalBoomerang) ? 0 : null,
				1 => Has(Bombs) ? 1 : null,
				2 => Has(Arrows) && Has(Bow) ? 2 : null,
				4 => Has(Candle) ? 4 : null,
				5 => Has(Flute) ? 5 : null,
				6 => Has(Food) ? 6 : null,
				7 => Has(Potion) ? 7 : null,
				8 => Has(Rod) ? 8 : null,
				15 => Has(Letter) ? 9 : null,
				_ => null
			};
			if(index != null) {
				DrawItem(context, index.Value, area);
			}
		}

		private void DrawItem(DrawingContext context, int index, Rect area)
		{
			switch(index) {
				case 0: DrawIcon(context, GamePanelIcon.Boomerang, area, Has(WoodenBoomerang) || Has(MagicalBoomerang), Has(MagicalBoomerang) ? BlueBrush : BrownBrush, BrownBrush); break;
				case 1: DrawIcon(context, GamePanelIcon.Bomb, area, Has(Bombs), BlueBrush, OrangeBrush); break;
				case 2: DrawIcon(context, GamePanelIcon.Arrow, area, Has(Arrows), _inventory[Arrows] == 2 ? LightBlueBrush : GreenBrush, BrownBrush); break;
				case 3: DrawIcon(context, GamePanelIcon.Bow, area, Has(Bow), BrownBrush, GreenBrush); break;
				case 4: DrawIcon(context, GamePanelIcon.Candle, area, Has(Candle), _inventory[Candle] == 2 ? RedBrush : BlueBrush, OrangeBrush); break;
				case 5: DrawIcon(context, GamePanelIcon.Flute, area, Has(Flute), BrownBrush, DarkBrownBrush); break;
				case 6: DrawIcon(context, GamePanelIcon.Food, area, Has(Food), OrangeBrush, OrangeBrush); break;
				case 7: DrawIcon(context, GamePanelIcon.Potion, area, Has(Potion), _inventory[Potion] == 2 ? RedBrush : BlueBrush, BrownBrush); break;
				case 8: DrawIcon(context, GamePanelIcon.Rod, area, Has(Rod), BlueBrush, LightBlueBrush); break;
				case 9: DrawIcon(context, GamePanelIcon.Letter, area, Has(Letter), BlueBrush, BlueBrush); break;
			}
		}

		/// <summary>Slots are displayed on 2 columns</summary>
		private static Rect GetSlot(int index, double top)
		{
			return new Rect(20 + (index % 2) * 108, top + (index / 2) * 116, 92, 100);
		}

		private static void DrawSlot(DrawingContext context, Rect area, bool highlighted)
		{
			context.DrawRectangle(highlighted ? RedBrush : DisabledBrush, null, area.Inflate(4), 8, 8);
			context.DrawRectangle(SlotBrush, null, area, 5, 5);
		}

		private static void DrawIcon(DrawingContext context, GamePanelIcon icon, Rect area, bool enabled, IBrush main, IBrush second)
		{
			//Items that were not found yet are shown as a dark silhouette
			icon.Draw(context, area, enabled ? main : DisabledBrush, enabled ? second : DisabledDetailBrush, enabled ? WhiteBrush : DisabledDetailBrush);
		}
	}
}
