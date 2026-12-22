-- Cloud base builds after the schema review (#1810). Hand SQL: db:migrate
-- can't rename a column or make a partial index. Run this before db:migrate,
-- which would otherwise add an empty "providerMachineId" beside the old one.

-- The provider's id for the build machine, named apart from cloud_machine ids.
-- Only where the old name stands alone: a database made from the combined
-- cloud-base file already has the new one.
do $$
begin
  if exists (select 1 from information_schema.columns where table_name = 'cloud_base_build' and column_name = 'machineId')
     and not exists (select 1 from information_schema.columns where table_name = 'cloud_base_build' and column_name = 'providerMachineId') then
    alter table "cloud_base_build" rename column "machineId" to "providerMachineId";
  end if;
end $$;

-- The image each build saved, so an old base can be found and cleaned up.
alter table "cloud_base_build" add column if not exists "snapshot" text;

-- One build in flight per project, whatever presses Build at once.
create unique index if not exists "cloud_base_build_one_building_uidx"
  on "cloud_base_build" ("projectId") where status = 'building';
