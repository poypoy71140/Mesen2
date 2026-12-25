using Avalonia;
using Avalonia.Media;
using Mesen.Interop;
using System;
using System.Collections.Generic;
using System.Linq;

namespace Mesen.Controls
{
	/// <summary>
	/// Map of the current dungeon in The Legend of Zelda: rooms appear once they are visited, like in the game's menu.
	/// Rooms are numbered from 0 to 127 (16 columns, 8 rows), the same grid is shared by several dungeons.
	/// RAM addresses: https://datacrystal.tcrf.net/wiki/The_Legend_of_Zelda/RAM_map and
	/// https://datacrystal.tcrf.net/wiki/The_Legend_of_Zelda/Dungeon_Data (copied to $6B7E in RAM)
	/// </summary>
	public class ZeldaDungeonMap
	{
		private const int Columns = 16;
		private const int Rows = 8;
		private const int RoomCount = Columns * Rows;

		//Visible area, there is an empty border around the rooms like in the game
		private const int VisibleColumns = 9;
		private const int VisibleRows = 10;

		private const int CurrentRoom = 0xEB;
		private const int RoomFlags = 0x6FF; //128 bytes for levels 1 to 6, followed by 128 bytes for levels 7 to 9
		private const int VisitedFlag = 0x20; //The lower 4 bits are the doors that were opened (up, down, left, right)

		//Information about the dungeon ($6BAB-$6BCC in the cartridge version, the address is different in the disk version)
		private const int EntranceRoom = 2;
		private const int TriforceRoom = 3;
		private const int RoomFlagsAddress = 4; //2 bytes: address of the flags above
		private const int LevelNumber = 6;
		private const int RoomMask = 0x12; //1 byte per column, 1 bit per room
		private const int LevelInfoSize = RoomMask + Columns;

		//Doors of each room, relative to the information above ($687E and $68FE in the cartridge version)
		private const int VerticalDoors = -0x32D; //Bits 5-7: up, bits 2-4: down
		private const int HorizontalDoors = -0x2AD; //Bits 5-7: left, bits 2-4: right

		//Small map displayed by the game at the top of the screen (8x4 tiles, each tile contains 2 rooms)
		private const int ScreenMapRow = 3;
		private const int ScreenMapColumn = 2;
		private const int ScreenMapBottom = 64;
		private const int MaxDoorErrors = 3;
		private const int MapDotTile = 0x3E;

		private const int Up = 8;
		private const int Down = 4;
		private const int Left = 2;
		private const int Right = 1;
		private static readonly (int Flag, int X, int Y)[] Directions = { (Up, 0, -1), (Down, 0, 1), (Left, -1, 0), (Right, 1, 0) };

		private int[] _state = Array.Empty<int>();
		private bool[] _rooms = new bool[RoomCount]; //Rooms that are part of the current dungeon
		private int[] _passages = new int[RoomCount]; //Doors used by the player
		private byte[]? _verticalDoors;
		private byte[]? _horizontalDoors;
		private bool _hasAllRooms;
		private bool _isScreenMapRead;
		private int _triforceRoom = -1;
		private int _level;
		private int _linkRoom = -1;
		private int _previousRoom = -1;
		private int _stableCount;
		private int _searchDelay;

		public bool Update(int level, bool isPlaying, bool hasMap)
		{
			byte[] room = new byte[1];
			byte[] flags = new byte[RoomCount];
			uint flagOffset = (uint)(RoomFlags + (level >= 7 ? RoomCount : 0));
			if(!EmuApi.ReadConsoleMemory(MemoryType.NesInternalRam, CurrentRoom, room, 1) || !EmuApi.ReadConsoleMemory(MemoryType.NesInternalRam, flagOffset, flags, RoomCount)) {
				return false;
			}

			if(level != _level) {
				_level = level;
				_rooms = new bool[RoomCount];
				_passages = new int[RoomCount];
				_verticalDoors = null;
				_horizontalDoors = null;
				_hasAllRooms = false;
				_isScreenMapRead = false;
				_triforceRoom = -1;
				_linkRoom = -1;
				_previousRoom = -1;
				_searchDelay = 0;
			}

			int current = room[0] & 0x7F;
			_stableCount = current == _previousRoom ? _stableCount + 1 : 0;
			if(level > 0) {
				AddPassage(_previousRoom, current);
				if(!_isScreenMapRead && _verticalDoors == null) {
					FindLevelData(flags);
				}
				if(isPlaying && _stableCount >= 3 && !_isScreenMapRead) {
					ReadScreenMap(current, hasMap);
				}
				if(!_hasAllRooms && (flags[current] & VisitedFlag) != 0) {
					//Only show the visited rooms that are next to each other, other dungeons use the same flags
					_rooms = GetConnectedRooms(current, flags);
				}
			}
			_previousRoom = current;

			if(level == 0 || _rooms[current]) {
				//The position is unchanged in underground passages, which are not on the map
				_linkRoom = current;
			}

			int[] state = flags.Select((f, i) => _rooms[i] ? (f & 0x2F) | (_passages[i] << 8) | 0x1000 : 0)
				.Append(_linkRoom).Append(level).Append(_triforceRoom).Append(_verticalDoors != null ? 1 : 0).ToArray();
			if(state.AsSpan().SequenceEqual(_state)) {
				return false;
			}
			_state = state;
			return true;
		}

		private void AddPassage(int from, int to)
		{
			foreach((int flag, int x, int y) in Directions) {
				if(from >= 0 && GetNeighbor(from, x, y) == to) {
					_passages[from] |= flag;
					_passages[to] |= GetOpposite(flag);
				}
			}
		}

		/// <summary>Finds the information about the current dungeon in the cartridge's (or disk system's) RAM</summary>
		private void FindLevelData(byte[] flags)
		{
			if(_searchDelay-- > 0) {
				return;
			}
			_searchDelay = 10;

			int flagsAddress = RoomFlags + (_level >= 7 ? RoomCount : 0);
			foreach(MemoryType type in new[] { MemoryType.NesSaveRam, MemoryType.NesWorkRam }) {
				byte[] ram = new byte[Math.Max(0, EmuApi.GetGameMemorySize(type))];
				if(ram.Length < LevelInfoSize || !EmuApi.ReadConsoleMemory(type, 0, ram, (uint)ram.Length)) {
					continue;
				}

				for(int i = 0; i <= ram.Length - LevelInfoSize; i++) {
					if(
						ram[i + LevelNumber] == _level && ram[i + RoomFlagsAddress] == (flagsAddress & 0xFF) && ram[i + RoomFlagsAddress + 1] == (flagsAddress >> 8) &&
						ram[i + EntranceRoom] < RoomCount && ram[i + TriforceRoom] < RoomCount && (flags[ram[i + EntranceRoom]] & VisitedFlag) != 0 &&
						LoadLevelData(ram, i)
					) {
						return;
					}
				}
			}
		}

		/// <summary>
		/// The layout of the list of rooms (bit order and column shift) is determined by checking which one matches the doors.
		/// </summary>
		private bool LoadLevelData(byte[] ram, int start)
		{
			int entrance = ram[start + EntranceRoom];
			int triforce = ram[start + TriforceRoom];

			List<bool[]> layouts = new();
			for(int shift = 0; shift < Columns; shift++) {
				foreach(bool reversed in new[] { false, true }) {
					bool[] rooms = new bool[RoomCount];
					for(int i = 0; i < RoomCount; i++) {
						int row = i / Columns;
						int column = (i + shift) & (Columns - 1);
						rooms[i] = ((ram[start + RoomMask + column] >> (reversed ? row : 7 - row)) & 1) != 0;
					}
					if(rooms[entrance] && rooms[triforce]) {
						layouts.Add(rooms);
					}
				}
			}

			//Try the usual position of the doors first
			List<int> offsets = new() { start + VerticalDoors };
			offsets.AddRange(Enumerable.Range(0, Math.Max(0, ram.Length - RoomCount * 2)));
			int minErrors = MaxDoorErrors + 1;
			foreach(int offset in offsets) {
				if(offset < 0 || offset + RoomCount * 2 > ram.Length) {
					continue;
				}
				foreach(bool[] rooms in layouts) {
					int errors = GetDoorErrors(ram, offset, rooms, entrance, minErrors);
					if(errors < minErrors) {
						minErrors = errors;
						_rooms = rooms;
						_hasAllRooms = true;
						_triforceRoom = triforce;
						_verticalDoors = ram.AsSpan(offset, RoomCount).ToArray();
						_horizontalDoors = ram.AsSpan(offset + HorizontalDoors - VerticalDoors, RoomCount).ToArray();
					}
				}
				if(minErrors == 0) {
					break;
				}
			}
			return minErrors <= MaxDoorErrors;
		}

		/// <summary>
		/// Both sides of a door must match, and only the door of the entrance leads outside of the dungeon.
		/// Stops when the number of errors reaches the limit.
		/// </summary>
		private static int GetDoorErrors(byte[] ram, int offset, bool[] rooms, int entrance, int limit)
		{
			int errors = 0;
			int doors = 0;
			int walls = 0;
			for(int i = 0; i < RoomCount; i++) {
				if(!rooms[i]) {
					continue;
				}
				foreach((int flag, int x, int y) in Directions) {
					int neighbor = GetNeighbor(i, x, y);
					bool isDoor = !IsWall(ram, offset, i, flag);
					if(isDoor) {
						doors++;
					} else {
						walls++;
					}

					bool expected = neighbor >= 0 && rooms[neighbor] ? !IsWall(ram, offset, neighbor, GetOpposite(flag)) : (i == entrance && flag == Down);
					if(isDoor != expected && ++errors >= limit) {
						return errors;
					}
				}
			}
			return doors >= 10 && walls >= 10 ? errors : limit;
		}

		private static bool IsWall(byte[] ram, int offset, int room, int direction)
		{
			int value = ram[offset + room + (direction is Up or Down ? 0 : HorizontalDoors - VerticalDoors)];
			return ((value >> (direction is Up or Left ? 5 : 2)) & 7) == 1;
		}

		private static int GetOpposite(int direction)
		{
			return direction switch { Up => Down, Down => Up, Left => Right, _ => Left };
		}

		/// <summary>
		/// Uses the small map displayed by the game to complete (or verify) the data found in memory:
		/// a dot shows the position of the player, another one the Triforce, and the rooms are drawn in the background.
		/// </summary>
		private void ReadScreenMap(int current, bool hasMap)
		{
			byte[] sprites = new byte[256];
			byte[] nametable = new byte[0x400];
			byte[] tiles = new byte[0x1000];
			if(
				!EmuApi.ReadConsoleMemory(MemoryType.NesSpriteRam, 0, sprites, (uint)sprites.Length) ||
				!EmuApi.ReadConsoleMemory(MemoryType.NesNametableRam, 0, nametable, (uint)nametable.Length) ||
				!EmuApi.ReadConsoleMemory(MemoryType.NesChrRam, 0x1000, tiles, (uint)tiles.Length)
			) {
				return;
			}

			//Dots use the palette 0 for the player, and other palettes for the Triforce
			List<(int X, int Y, int Palette)> dots = new();
			for(int i = 0; i < sprites.Length; i += 4) {
				if(sprites[i + 1] == MapDotTile && sprites[i] < ScreenMapBottom) {
					dots.Add((sprites[i + 3], sprites[i], sprites[i + 2] & 3));
				}
			}

			List<(int X, int Y, int Palette)> link = dots.Where(dot => dot.Palette == 0).ToList();
			if(link.Count != 1) {
				return;
			}

			int row = current / Columns;
			int column = current % Columns;
			foreach((int x, int y, int palette) in dots) {
				if(palette != 0) {
					int triforce = GetNeighbor(current, (int)Math.Round((x - link[0].X) / 8.0), (int)Math.Round((y - link[0].Y) / 4.0));
					_triforceRoom = triforce >= 0 ? triforce : _triforceRoom;
				}
			}

			if(!hasMap) {
				return;
			}

			bool[] rooms = new bool[RoomCount];
			int shift = link[0].X / 8 - column;
			for(int i = 0; i < RoomCount; i++) {
				int tileColumn = i % Columns + shift;
				if(tileColumn is >= ScreenMapColumn and < ScreenMapColumn + 8) {
					int tile = nametable[(ScreenMapRow + i / Columns / 2) * 32 + tileColumn] * 16;
					int half = tile + (i / Columns % 2) * 4;
					rooms[i] = Enumerable.Range(0, 4).Any(line => (tiles[half + line] | tiles[half + line + 8]) != 0);
				}
			}

			if(rooms[current] && rooms.Count(r => r) > 4) {
				_isScreenMapRead = true;
				if(!rooms.AsSpan().SequenceEqual(_rooms)) {
					//What the game displays is always right
					_verticalDoors = null;
					_horizontalDoors = null;
				}
				_rooms = rooms;
				_hasAllRooms = true;
			}
		}

		private static bool[] GetConnectedRooms(int start, byte[] flags)
		{
			bool[] rooms = new bool[RoomCount];
			Stack<int> stack = new();
			stack.Push(start);
			while(stack.Count > 0) {
				int room = stack.Pop();
				if(rooms[room]) {
					continue;
				}
				rooms[room] = true;
				foreach((_, int x, int y) in Directions) {
					int neighbor = GetNeighbor(room, x, y);
					if(neighbor >= 0 && (flags[neighbor] & VisitedFlag) != 0) {
						stack.Push(neighbor);
					}
				}
			}
			return rooms;
		}

		private static int GetNeighbor(int room, int x, int y)
		{
			int column = room % Columns + x;
			int row = room / Columns + y;
			return column is >= 0 and < Columns && row is >= 0 and < Rows ? row * Columns + column : -1;
		}

		/// <summary>0: open, 1: wall, 2-3: wall that can be walked through, 4: can be bombed, 5-6: locked, 7: opens when the room is cleared</summary>
		private bool IsDoorVisible(int room, int direction)
		{
			if(((_state[room] | (_state[room] >> 8)) & direction) != 0) {
				return true;
			}
			byte[]? doors = direction is Up or Down ? _verticalDoors : _horizontalDoors;
			//Never show more than the game does: other types of doors are only displayed once they are opened or used
			return doors != null && ((doors[room] >> (direction is Up or Left ? 5 : 2)) & 7) == 0;
		}

		/// <summary>Dungeons are at most 8 columns wide, center them in the visible area</summary>
		private double GetFirstColumn()
		{
			List<int> columns = Enumerable.Range(0, RoomCount).Where(i => _rooms[i]).Select(i => i % Columns).ToList();
			return columns.Count > 0 ? (columns.Min() + columns.Max() + 1 - VisibleColumns) / 2.0 : 0;
		}

		/// <param name="colors">Colors of the background and of the rooms that were not visited</param>
		public void Draw(DrawingContext context, Rect area, bool hasMap, bool hasCompass, int[] colors, Action<Rect> drawLink, Action<Rect> drawTriforce)
		{
			if(_state.Length == 0) {
				return;
			}

			using DrawingContext.PushedState options = context.PushRenderOptions(new RenderOptions() { EdgeMode = EdgeMode.Aliased });
			if(_level == 0) {
				//Same as the game: only the position is known in Hyrule
				Size screen = new(area.Width / Columns, area.Height / Rows);
				context.FillRectangle(NesSprite.GetBrush(0x00), area);
				Rect position = new(area.X + (_linkRoom % Columns) * screen.Width, area.Y + (_linkRoom / Columns) * screen.Height, screen.Width, screen.Height);
				drawLink(ClampTo(position.Inflate(screen.Width / 7), area));
				return;
			}

			IBrush unvisited = NesSprite.GetBrush(colors[1]);
			context.FillRectangle(NesSprite.GetBrush(colors[0]), area);
			for(int i = 0; i < RoomCount; i++) {
				bool visited = (_state[i] & VisitedFlag) != 0;
				if(!_rooms[i] || (!visited && !hasMap)) {
					continue;
				}

				Rect cell = GetCell(area, i);
				Rect room = cell.Deflate(new Thickness(cell.Width / 8, cell.Height / 8));
				context.FillRectangle(visited ? Brushes.Black : unvisited, room);
				if(visited) {
					DrawDoors(context, i, cell, room);
				}
			}

			if(hasCompass) {
				DrawMarker(context, area, _triforceRoom, 0.95, drawTriforce);
			}
			DrawMarker(context, area, _linkRoom, 0.72, drawLink);
		}

		private void DrawMarker(DrawingContext context, Rect area, int room, double size, Action<Rect> draw)
		{
			if(room >= 0) {
				Rect cell = GetCell(area, room);
				context.FillRectangle(Brushes.Black, cell.Deflate(new Thickness(cell.Width / 8, cell.Height / 8)));
				draw(ClampTo(cell.CenterRect(new Rect(cell.Size * size)), area));
			}
		}

		/// <summary>Pictures can be larger than the rooms, keep them inside the map</summary>
		private static Rect ClampTo(Rect rect, Rect area)
		{
			return new Rect(Math.Clamp(rect.X, area.X, area.Right - rect.Width), Math.Clamp(rect.Y, area.Y, area.Bottom - rect.Height), rect.Width, rect.Height);
		}

		private void DrawDoors(DrawingContext context, int room, Rect cell, Rect inside)
		{
			double width = cell.Width / 4;
			double height = cell.Height / 4;
			foreach((int flag, _, _) in Directions) {
				if(IsDoorVisible(room, flag)) {
					context.FillRectangle(Brushes.Black, flag switch {
						Up => new Rect(cell.Center.X - width / 2, cell.Y, width, inside.Y - cell.Y),
						Down => new Rect(cell.Center.X - width / 2, inside.Bottom, width, cell.Bottom - inside.Bottom),
						Left => new Rect(cell.X, cell.Center.Y - height / 2, inside.X - cell.X, height),
						_ => new Rect(inside.Right, cell.Center.Y - height / 2, cell.Right - inside.Right, height)
					});
				}
			}
		}

		private Rect GetCell(Rect area, int room)
		{
			double width = area.Width / VisibleColumns;
			double height = area.Height / VisibleRows;
			return new Rect(area.X + (room % Columns - GetFirstColumn()) * width, area.Y + (room / Columns + 1) * height, width, height);
		}
	}
}
