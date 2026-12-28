const PRESENTATIONS: [(&str, &str); 146] = [
    ("_$Access$_.Access", "Доступ. Доступ"),
    ("_$Access$_.AccessDenied", "Доступ. Отказ в доступе"),
    ("_$DamagedEntry$_", "Повреждение журнала"),
    (
        "_$Data$_.DataHistorySettingsUpdate",
        "Данные. Изменение настроек истории данных",
    ),
    ("_$Data$_.Delete", "Данные. Удаление"),
    (
        "_$Data$_.DeletePredefinedData",
        "Данные. Удаление предопределенных данных",
    ),
    ("_$Data$_.DeleteVersions", "Данные. Удаление версий"),
    (
        "_$Data$_.LabelsOfMandatoryAccessControlUpdate",
        "Данные. Изменение меток мандатного разграничения доступа",
    ),
    (
        "_$Data$_.LabelsOfMandatoryAccessControlUpdateError",
        "Данные. Ошибка изменения меток мандатного разграничения доступа",
    ),
    ("_$Data$_.New", "Данные. Добавление"),
    (
        "_$Data$_.NewPredefinedData",
        "Данные. Добавление предопределенных данных",
    ),
    ("_$Data$_.NewVersion", "Данные. Добавление версии"),
    ("_$Data$_.Post", "Данные. Проведение"),
    (
        "_$Data$_.PredefinedDataInitialization",
        "Данные. Инициализация предопределенных данных",
    ),
    (
        "_$Data$_.PredefinedDataInitializationDataNotFound",
        "Данные. Инициализация предопределенных данных, данные не найдены",
    ),
    (
        "_$Data$_.SetPredefinedDataInitialization",
        "Данные. Установка инициализации предопределенных данных",
    ),
    (
        "_$Data$_.SetStandardODataInterfaceContent",
        "Данные. Изменение состава стандартного интерфейса OData",
    ),
    (
        "_$Data$_.SetVersionComment",
        "Данные. Установка комментария версии",
    ),
    (
        "_$Data$_.TotalsMaxPeriodUpdate",
        "Данные. Изменение максимального периода рассчитанных итогов",
    ),
    (
        "_$Data$_.TotalsMinPeriodUpdate",
        "Данные. Изменение минимального периода рассчитанных итогов",
    ),
    (
        "_$Data$_.TotalsPeriodUpdate",
        "Данные. Изменение максимального периода рассчитанных итогов",
    ),
    ("_$Data$_.Unpost", "Данные. Отмена проведения"),
    ("_$Data$_.Update", "Данные. Изменение"),
    (
        "_$Data$_.UpdatePredefinedData",
        "Данные. Изменение предопределенных данных",
    ),
    (
        "_$Debug$_.DebugTargetAttach",
        "Отладка. Подключение предмета отладки",
    ),
    (
        "_$Debug$_.DebugTargetDetach",
        "Отладка. Отключение предмета отладки",
    ),
    (
        "_$Debug$_.ExpressionEvaluation",
        "Отладка. Вычисление выражения",
    ),
    (
        "_$InfoBase$_.AdditionalAuthenticationSettingsUpdate",
        "Информационная база. Изменение дополнительных настроек аутентификации",
    ),
    (
        "_$InfoBase$_.AdditionalAuthenticationSettingsUpdateError",
        "Информационная база. Ошибка изменения дополнительных настроек аутентификации",
    ),
    (
        "_$InfoBase$_.AdministrationParametersChange",
        "Информационная база. Изменение административных параметров",
    ),
    (
        "_$InfoBase$_.ConfigExtensionUpdate",
        "Информационная база. Изменение расширения конфигурации",
    ),
    (
        "_$InfoBase$_.ConfigExtensionUpdateError",
        "Информационная база. Ошибка изменения расширения конфигурации",
    ),
    (
        "_$InfoBase$_.ConfigUpdate",
        "Информационная база. Изменение конфигурации",
    ),
    (
        "_$InfoBase$_.ConfigUpdateError",
        "Информационная база. Ошибка изменения конфигурации",
    ),
    (
        "_$InfoBase$_.DBConfigBackgroundUpdateCancel",
        "Информационная база. Отмена фонового обновления конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DBConfigBackgroundUpdateError",
        "Информационная база. Ошибка фонового обновления конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DBConfigBackgroundUpdateFinish",
        "Информационная база. Завершение фонового обновления конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DBConfigBackgroundUpdateResume",
        "Информационная база. Продолжение фонового обновления конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DBConfigBackgroundUpdateStart",
        "Информационная база. Запуск фонового обновления конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DBConfigBackgroundUpdateSuspend",
        "Информационная база. Приостановка фонового обновления конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DBConfigExtensionDelete",
        "Информационная база. Удаление расширения конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DBConfigExtensionDeleteError",
        "Информационная база. Ошибка удаления расширения конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DBConfigExtensionInsert",
        "Информационная база. Добавление расширения конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DBConfigExtensionInsertError",
        "Информационная база. Ошибка добавления расширения конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DBConfigExtensionUpdate",
        "Информационная база. Изменение расширения конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DBConfigExtensionUpdateError",
        "Информационная база. Ошибка изменения расширения конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DBConfigUpdate",
        "Информационная база. Изменение конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DBConfigUpdateError",
        "Информационная база. Ошибка изменения конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DBConfigUpdateStart",
        "Информационная база. Запуск обновления конфигурации базы данных",
    ),
    (
        "_$InfoBase$_.DumpError",
        "Информационная база. Ошибка выгрузки в файл",
    ),
    (
        "_$InfoBase$_.DumpFinish",
        "Информационная база. Окончание выгрузки в файл",
    ),
    (
        "_$InfoBase$_.DumpStart",
        "Информационная база. Начало выгрузки в файл",
    ),
    (
        "_$InfoBase$_.EraseData",
        "Информационная база. Удаление данных информационной базы",
    ),
    (
        "_$InfoBase$_.EraseDataError",
        "Информационная база. Ошибка удаление данных информационной базы",
    ),
    (
        "_$InfoBase$_.EventLogReduce",
        "Информационная база. Сокращение журнала регистрации",
    ),
    (
        "_$InfoBase$_.EventLogReduceError",
        "Информационная база. Ошибка сокращения журнала регистрации",
    ),
    (
        "_$InfoBase$_.EventLogSettingsUpdate",
        "Информационная база. Изменение настроек журнала регистрации",
    ),
    (
        "_$InfoBase$_.EventLogSettingsUpdateError",
        "Информационная база. Ошибка изменения настроек журнала регистрации",
    ),
    (
        "_$InfoBase$_.ExclusiveModeChange",
        "Информационная база. Изменение режима монопольного доступа к текущей области",
    ),
    (
        "_$InfoBase$_.ExclusiveModeChangeError",
        "Информационная база. Ошибка изменения режима монопольного доступа к текущей области",
    ),
    (
        "_$InfoBase$_.InfoBaseAdmParamsUpdate",
        "Информационная база. Изменение параметров информационной базы",
    ),
    (
        "_$InfoBase$_.InfoBaseAdmParamsUpdateError",
        "Информационная база. Ошибка изменения параметров информационной базы",
    ),
    (
        "_$InfoBase$_.IntegrationServiceActiveUpdate",
        "Информационная база. Изменение активности сервиса интеграции",
    ),
    (
        "_$InfoBase$_.IntegrationServiceSettingsUpdate",
        "Информационная база. Изменение настроек сервиса интеграции",
    ),
    (
        "_$InfoBase$_.LabelsOfMandatoryAccessControlUpdate",
        "Информационная база. Изменение меток мандатного разграничения доступа",
    ),
    (
        "_$InfoBase$_.LabelsOfMandatoryAccessControlUpdateError",
        "Информационная база. Ошибка изменения меток мандатного разграничения доступа",
    ),
    (
        "_$InfoBase$_.MasterNodeUpdate",
        "Информационная база. Изменение главного узла",
    ),
    (
        "_$InfoBase$_.ParametersUpdate",
        "Информационная база. Изменение параметров информационной базы",
    ),
    (
        "_$InfoBase$_.ParametersUpdateError",
        "Информационная база. Ошибка изменения параметров информационной базы",
    ),
    (
        "_$InfoBase$_.PasswordCompromiseCheckListUpdate",
        "Информационная база. Изменение списка проверки раскрытия пароля",
    ),
    (
        "_$InfoBase$_.PasswordCompromiseCheckListUpdateError",
        "Информационная база. Ошибка изменения списка проверки раскрытия пароля",
    ),
    (
        "_$InfoBase$_.PasswordCompromiseCheckServiceError",
        "Информационная база. Ошибка сервиса проверки раскрытия пароля",
    ),
    (
        "_$InfoBase$_.PredefinedDataUpdate",
        "Информационная база. Обновление предопределенных данных",
    ),
    (
        "_$InfoBase$_.RegionalSettingsChange",
        "Информационная база. Изменение региональных установок",
    ),
    (
        "_$InfoBase$_.RegionalSettingsChangeError",
        "Информационная база. Ошибка изменения региональных установок",
    ),
    (
        "_$InfoBase$_.RegionalSettingsUpdate",
        "Информационная база. Изменение региональных установок",
    ),
    (
        "_$InfoBase$_.RestoreError",
        "Информационная база. Ошибка загрузки из файла",
    ),
    (
        "_$InfoBase$_.RestoreFinish",
        "Информационная база. Окончание загрузки из файла",
    ),
    (
        "_$InfoBase$_.RestoreStart",
        "Информационная база. Начало загрузки из файла",
    ),
    (
        "_$InfoBase$_.RoleUpdate",
        "Информационная база. Изменение роли",
    ),
    (
        "_$InfoBase$_.SecondAuthenticationFactorTemplateDelete",
        "Информационная база. Удаление шаблона второго фактора аутентификации",
    ),
    (
        "_$InfoBase$_.SecondAuthenticationFactorTemplateNew",
        "Информационная база. Добавление шаблона второго фактора аутентификации",
    ),
    (
        "_$InfoBase$_.SecondAuthenticationFactorTemplateUpdate",
        "Информационная база. Изменение шаблона второго фактора аутентификации",
    ),
    (
        "_$InfoBase$_.SecondFactorAuthTemplateDelete",
        "Информационная база. Удаление шаблона второго фактора аутентификации",
    ),
    (
        "_$InfoBase$_.SecondFactorAuthTemplateNew",
        "Информационная база. Добавление шаблона второго фактора аутентификации",
    ),
    (
        "_$InfoBase$_.SecondFactorAuthTemplateUpdate",
        "Информационная база. Изменение шаблона второго фактора аутентификации",
    ),
    (
        "_$InfoBase$_.SecurityProfileChange",
        "Информационная база. Изменение профиля безопасности",
    ),
    (
        "_$InfoBase$_.SessionLockChange",
        "Информационная база. Изменение блокировки начала сеансов",
    ),
    (
        "_$InfoBase$_.SessionLockChangeError",
        "Информационная база. Ошибка изменения блокировки начала сеансов",
    ),
    (
        "_$InfoBase$_.SetPredefinedDataUpdate",
        "Информационная база. Установка обновления предопределенных данных",
    ),
    (
        "_$InfoBase$_.TARImportant",
        "Тестирование и исправление. Ошибка",
    ),
    (
        "_$InfoBase$_.TARInfo",
        "Тестирование и исправление. Сообщение",
    ),
    (
        "_$InfoBase$_.TARMess",
        "Тестирование и исправление. Предупреждение",
    ),
    (
        "_$InfoBase$_.UserPasswordPolicyDelete",
        "Информационная база. Удаление политики паролей пользователей",
    ),
    (
        "_$InfoBase$_.UserPasswordPolicyDeleteError",
        "Информационная база. Ошибка удаления политики паролей пользователей",
    ),
    (
        "_$InfoBase$_.UserPasswordPolicyNew",
        "Информационная база. Добавление политики паролей пользователей",
    ),
    (
        "_$InfoBase$_.UserPasswordPolicyNewError",
        "Информационная база. Ошибка добавления политики паролей пользователей",
    ),
    (
        "_$InfoBase$_.UserPasswordPolicyUpdate",
        "Информационная база. Изменение политики паролей пользователей",
    ),
    (
        "_$InfoBase$_.UserPasswordPolicyUpdateError",
        "Информационная база. Ошибка изменения политики паролей пользователей",
    ),
    (
        "_$InfoBase$_.VerifyAndRepairImportant",
        "Тестирование и исправление. Ошибка",
    ),
    (
        "_$InfoBase$_.VerifyAndRepairInfo",
        "Тестирование и исправление. Сообщение",
    ),
    (
        "_$InfoBase$_.VerifyAndRepairMessage",
        "Тестирование и исправление. Предупреждение",
    ),
    ("_$Job$_.Cancel", "Фоновое задание. Отмена"),
    ("_$Job$_.Error", "Фоновое задание. Ошибка выполнения"),
    ("_$Job$_.Fail", "Фоновое задание. Ошибка выполнения"),
    ("_$Job$_.Finish", "Фоновое задание. Успешное завершение"),
    ("_$Job$_.Start", "Фоновое задание. Запуск"),
    ("_$Job$_.Succeed", "Фоновое задание. Успешное завершение"),
    (
        "_$Job$_.Terminate",
        "Фоновое задание. Принудительное завершение",
    ),
    (
        "_$OpenIDProvider$_.NegativeAssertion",
        "Провайдер OpenID. Отклонено",
    ),
    (
        "_$OpenIDProvider$_.PositiveAssertion",
        "Провайдер OpenID. Подтверждено",
    ),
    ("_$PerformError$_", "Ошибка выполнения"),
    (
        "_$PredefinedData$_.Initialization",
        "Данные. Инициализация предопределенных данных, данные не найдены",
    ),
    (
        "_$Session$_.AddInAttach",
        "Сеанс. Подключение внешней компоненты",
    ),
    (
        "_$Session$_.AddInAttachError",
        "Сеанс. Ошибка подключения внешней компоненты",
    ),
    ("_$Session$_.Authentication", "Сеанс. Аутентификация"),
    (
        "_$Session$_.AuthenticationError",
        "Сеанс. Ошибка аутентификации",
    ),
    (
        "_$Session$_.AuthenticationFirstFactor",
        "Сеанс. Аутентификация первый фактор",
    ),
    (
        "_$Session$_.ConfigExtensionApplyError",
        "Сеанс. Ошибка применения расширения конфигурации",
    ),
    (
        "_$Session$_.DataZoneChange",
        "Сеанс. Изменение текущей области",
    ),
    (
        "_$Session$_.DataZoneChangeError",
        "Сеанс. Ошибка изменения текущей области",
    ),
    (
        "_$Session$_.ExternalDataProcessorConnect",
        "Сеанс. Подключение внешней обработки",
    ),
    (
        "_$Session$_.ExternalDataProcessorConnectError",
        "Сеанс. Ошибка подключения внешней обработки",
    ),
    (
        "_$Session$_.ExternalReportConnect",
        "Сеанс. Подключение внешнего отчета",
    ),
    (
        "_$Session$_.ExternalReportConnectError",
        "Сеанс. Ошибка подключения внешнего отчета",
    ),
    ("_$Session$_.Finish", "Сеанс. Завершение"),
    (
        "_$Session$_.PasswordChangeError",
        "Сеанс. Ошибка смены пароля",
    ),
    (
        "_$Session$_.PasswordCompromiseCheckServiceErrorOnAuthentication",
        "Сеанс. Ошибка сервиса проверки раскрытия пароля при аутентификации",
    ),
    (
        "_$Session$_.PasswordRecoveryAttempt",
        "Сеанс. Попытка восстановления пароля",
    ),
    (
        "_$Session$_.PasswordRecoveryAttemptError",
        "Сеанс. Ошибка попытки восстановления пароля",
    ),
    (
        "_$Session$_.PasswordRequirementsViolationOnAuthentication",
        "Сеанс. Несоответствие пароля требованиям при аутентификации",
    ),
    ("_$Session$_.Start", "Сеанс. Начало"),
    ("_$Transaction$_.Begin", "Транзакция. Начало"),
    ("_$Transaction$_.Commit", "Транзакция. Фиксация"),
    ("_$Transaction$_.Rollback", "Транзакция. Отмена"),
    (
        "_$User$_.AuthenticationLock",
        "Пользователи. Блокировка аутентификации",
    ),
    (
        "_$User$_.AuthenticationLockError",
        "Пользователи. Ошибка блокировки аутентификации",
    ),
    (
        "_$User$_.AuthenticationUnlock",
        "Пользователи. Разблокировка аутентификации",
    ),
    (
        "_$User$_.AuthenticationUnlockError",
        "Пользователи. Ошибка разблокировки аутентификации",
    ),
    ("_$User$_.Delete", "Пользователи. Удаление"),
    ("_$User$_.DeleteError", "Пользователи. Ошибка удаления"),
    ("_$User$_.New", "Пользователи. Добавление"),
    ("_$User$_.NewError", "Пользователи. Ошибка добавления"),
    (
        "_$User$_.PermissionChange",
        "Пользователи. Изменение прав доступа",
    ),
    ("_$User$_.Update", "Пользователи. Изменение"),
    ("_$User$_.UpdateError", "Пользователи. Ошибка изменения"),
];

pub(crate) fn event_presentation(name: &str) -> String {
    PRESENTATIONS
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(name))
        .map_or(name, |(_, shown)| shown)
        .to_string()
}
