use super::L5Msg;

pub(crate) static MESSAGES: &[L5Msg] = &[
    L5Msg {
        key: "accnt:IDS_ACCNTREG_EXTDIMCOLLECTION_TYPE_PRESENT",
        ru: "Регистр бухгалтерии субконто",
        en: "Accounting register Ext dimensions",
    },
    L5Msg {
        key: "accnt:IDS_ACCNTREG_LIST_TYPE_PRESENT",
        ru: "Регистр бухгалтерии список",
        en: "Accounting register List",
    },
    L5Msg {
        key: "accnt:IDS_ACCNTREG_MANAGER_TYPE_PRESENT",
        ru: "Регистр бухгалтерии  менеджер",
        en: "Accounting register Manager",
    },
    L5Msg {
        key: "accnt:IDS_ACCNTREG_RECORDKEY_TYPE_PRESENT",
        ru: "Регистр бухгалтерии ключ записи",
        en: "Accounting register Record key",
    },
    L5Msg {
        key: "accnt:IDS_ACCNTREG_RECORDSET_TYPE_PRESENT",
        ru: "Регистр бухгалтерии набор записей",
        en: "Accounting register Record set",
    },
    L5Msg {
        key: "accnt:IDS_ACCNTREG_RECORD_TYPE_PRESENT",
        ru: "Регистр бухгалтерии запись",
        en: "Accounting register Record",
    },
    L5Msg {
        key: "accnt:IDS_ACCNTREG_SEL_TYPE_PRESENT",
        ru: "Регистр бухгалтерии выборка",
        en: "Accounting register Selected data",
    },
    L5Msg {
        key: "accnt:IDS_CHART_OF_ACCOUNTS_EXTDIMROW_TYPE_PRESENT",
        ru: "План счетов виды субконто строка",
        en: "Chart of accounts Ext dimension types Row",
    },
    L5Msg {
        key: "accnt:IDS_CHART_OF_ACCOUNTS_EXTDIM_TYPE_PRESENT",
        ru: "План счетов виды субконто",
        en: "Chart of accounts Ext dimension types",
    },
    L5Msg {
        key: "accnt:IDS_CHART_OF_ACCOUNTS_LIST_TYPE_PRESENT",
        ru: "План счетов список",
        en: "Chart of accounts List",
    },
    L5Msg {
        key: "accnt:IDS_CHART_OF_ACCOUNTS_MANAGER_TYPE_PRESENT",
        ru: "План счетов менеджер",
        en: "Chart of accounts Manager",
    },
    L5Msg {
        key: "accnt:IDS_CHART_OF_ACCOUNTS_OBJECT_TYPE_PRESENT",
        ru: "План счетов объект",
        en: "Chart of accounts Object",
    },
    L5Msg {
        key: "accnt:IDS_CHART_OF_ACCOUNTS_REF_TYPE_PRESENT",
        ru: "План счетов ссылка",
        en: "Chart of accounts Ref",
    },
    L5Msg {
        key: "accnt:IDS_CHART_OF_ACCOUNTS_SEL_TYPE_PRESENT",
        ru: "План счетов выборка",
        en: "Chart of accounts Selected data",
    },
    L5Msg {
        key: "accnt:IDS_CHART_OF_ACCOUNTS_TABULARPARTROW_TYPE_PRESENT",
        ru: "План счетов табличная часть строка",
        en: "Chart of accounts Tabular section Row",
    },
    L5Msg {
        key: "accnt:IDS_CHART_OF_ACCOUNTS_TABULARPART_TYPE_PRESENT",
        ru: "План счетов табличная часть",
        en: "Chart of accounts Tabular section",
    },
    L5Msg {
        key: "backend:IDS_BADLOCKNAMESPACE",
        ru: "Неверное имя пространства блокировок - ",
        en: "Invalid lock namespace name - ",
    },
    L5Msg {
        key: "backend:IDS_CANT_GET_NEWOBJECTREF",
        ru: "Получение новой ссылки доступно только для нового объекта.",
        en: "Getting a new reference is only available for a new object.",
    },
    L5Msg {
        key: "backend:IDS_CANT_ORDER_BY_THIS_FIELD",
        ru: "Выборка может быть упорядочена только по реквизитам, имеющими базовый тип и для которых установлен признак индексирования",
        en: "Selected data can only be ordered by attributes of base type with indexing flag set",
    },
    L5Msg {
        key: "backend:IDS_CANT_SET_NEWOBJECTREF",
        ru: "Ссылку можно устанавливать только для нового объекта.",
        en: "A reference can be set only for a new object.",
    },
    L5Msg {
        key: "backend:IDS_CONTEXT_EVENTLOG_COLUMNNAME_ERROR",
        ru: "Неправильное имя колонки журнала регистрации.",
        en: "Invalid event log column name.",
    },
    L5Msg {
        key: "backend:IDS_DATAEXCHANGEENDPOINTS_OBJECT_TYPE_PRESENT",
        ru: "План обмена объект",
        en: "Exchange plan Object",
    },
    L5Msg {
        key: "backend:IDS_DATAEXCHANGEENDPOINT_LIST_TYPE_PRESENT",
        ru: "План обмена список",
        en: "Exchange plan List",
    },
    L5Msg {
        key: "backend:IDS_DATAEXCHANGEENDPOINT_MANAGER_TYPE_PRESENT",
        ru: "План обмена менеджер",
        en: "Exchange plan Manager",
    },
    L5Msg {
        key: "backend:IDS_DATAEXCHANGEENDPOINT_REF_TYPE_PRESENT",
        ru: "План обмена ссылка",
        en: "Exchange plan Ref",
    },
    L5Msg {
        key: "backend:IDS_DATAEXCHANGEENDPOINT_SEL_TYPE_PRESENT",
        ru: "План обмена выборка",
        en: "Exchange plan Selected data",
    },
    L5Msg {
        key: "backend:IDS_DATAEXCHANGEENDPOINT_TABULARPARTROW_TYPE_PRESENT",
        ru: "План обмена табличная часть строка",
        en: "Exchange plan Tabular section Row",
    },
    L5Msg {
        key: "backend:IDS_DATAEXCHANGEENDPOINT_TABULARPART_TYPE_PRESENT",
        ru: "План обмена табличная часть",
        en: "Exchange plan Tabular section",
    },
    L5Msg {
        key: "backend:IDS_DATALOCK_CAN_USE_ONLY_IN_TRANSACTION",
        ru: "Использование блокировки допустимо только внутри транзакции в режиме управляемых блокировок!",
        en: "In the managed lock mode, using locks is only allowed within transactions!",
    },
    L5Msg {
        key: "backend:IDS_DBERROR_ACCESS",
        ru: "Нарушение прав доступа!",
        en: "Access violation!",
    },
    L5Msg {
        key: "backend:IDS_DBERROR_DATA_FILL_ERROR",
        ru: "При проверке заполненности данных произошли ошибки",
        en: "Errors occurred upon checking data population",
    },
    L5Msg {
        key: "backend:IDS_DBERROR_LOADINCOMPATIBLE",
        ru: "Действие не может выполняться в режиме загрузки данных",
        en: "This action cannot be performed during data loading",
    },
    L5Msg {
        key: "backend:IDS_DBERROR_LOCKING",
        ru: "Конфликт блокировок при выполнении транзакции:",
        en: "Lock conflict during the transaction:",
    },
    L5Msg {
        key: "backend:IDS_DBERROR_RECORDLOCKING",
        ru: "Не удалось заблокировать запись. Действие (изменение, удаление или блокировка записи) не выполнено.",
        en: "Cannot lock the record. The operation (adding, deleting, or locking a record) is canceled.",
    },
    L5Msg {
        key: "backend:IDS_DBERROR_REFISNOTUNIQUE",
        ru: "Ошибка при попытке вставки записи с неуникальным значением ссылки.",
        en: "Cannot insert a record with a nonunique reference value.",
    },
    L5Msg {
        key: "backend:IDS_DBERROR_TEST_VALID",
        ru: "Запись не верна!",
        en: "Record is invalid!",
    },
    L5Msg {
        key: "backend:IDS_DBERROR_TXNPREERROR",
        ru: "В данной транзакции уже происходили ошибки!",
        en: "Errors occurred earlier in this transaction!",
    },
    L5Msg {
        key: "backend:IDS_DBERROR_UNIQUE",
        ru: "Запись с такими ключевыми полями существует!",
        en: "Record with these key fields exists!",
    },
    L5Msg {
        key: "backend:IDS_DBERROR_WRITE",
        ru: "Ошибка записи!",
        en: "Write error!",
    },
    L5Msg {
        key: "backend:IDS_DBOBJECT_NOTFOUND",
        ru: "<Объект не найден>",
        en: "<Object not found>",
    },
    L5Msg {
        key: "backend:IDS_DBOBJERROR_CALLBACK",
        ru: "Ошибка при выполнении обработчика",
        en: "Error running processor",
    },
    L5Msg {
        key: "backend:IDS_DBOBJERROR_MODIFIED",
        ru: "Операция не может быть выполнена, так как данные объекта модифицированы!",
        en: "Operation cannot be performed because object data have been modified!",
    },
    L5Msg {
        key: "backend:IDS_DBOBJERROR_VERSION",
        ru: "Операция не может быть выполнена из-за несоответствия версии или отсутствия записи базы данных (возможно, запись была изменена или удалена)!",
        en: "Operation cannot be performed due to version mismatch or lack of database record (entry may have been modified or deleted)!",
    },
    L5Msg {
        key: "backend:IDS_EMPTY_SEARCH_STRING",
        ru: "Поисковое выражение не задано или задано неверно",
        en: "The search expression is not specified or invalid",
    },
    L5Msg {
        key: "backend:IDS_ERROR_DBLOCKED1",
        ru: "База данных заблокирована",
        en: "Database locked",
    },
    L5Msg {
        key: "backend:IDS_ERROR_EMPTY_FIELD",
        ru: "Значение поля \"&\" не может быть пустым!",
        en: "\"&\" field value cannot be empty!",
    },
    L5Msg {
        key: "backend:IDS_ERROR_EMPTY_PERIOD",
        ru: "Период не может быть пустым!",
        en: "Period cannot be empty!",
    },
    L5Msg {
        key: "backend:IDS_ERROR_OBJLOCKED0",
        ru: "Ошибка блокировки объекта. Объект уже заблокирован:",
        en: "Object lock error. Object already locked:",
    },
    L5Msg {
        key: "backend:IDS_ERROR_OBJLOCKED1",
        ru: "компьютер: ",
        en: "computer: ",
    },
    L5Msg {
        key: "backend:IDS_ERROR_OBJLOCKED2",
        ru: "пользователь: ",
        en: "user: ",
    },
    L5Msg {
        key: "backend:IDS_ERROR_OBJLOCKED3",
        ru: "сеанс: ",
        en: "session: ",
    },
    L5Msg {
        key: "backend:IDS_ERROR_OBJLOCKED4",
        ru: "начат: %s в %s",
        en: "started: %s at %s",
    },
    L5Msg {
        key: "backend:IDS_ERROR_OBJLOCKED6",
        ru: "приложение: ",
        en: "application:",
    },
    L5Msg {
        key: "backend:IDS_ERR_INVALID_PROPERTY_NAME",
        ru: "Свойство %s не является свойством объекта метаданных %s.",
        en: "Property %s does not belong to metadata object %s.",
    },
    L5Msg {
        key: "backend:IDS_ERR_NOTEXCLUSIVEMODE",
        ru: "Должен быть установлен монопольный режим",
        en: "Exclusive mode must be set",
    },
    L5Msg {
        key: "backend:IDS_ERR_NOT_SET_SELECT_CONDITION_BY_RECORDER",
        ru: "Не установлен отбор по регистратору",
        en: "Register filter is not set",
    },
    L5Msg {
        key: "backend:IDS_ERR_NO_CORRESPONDING_RECORD",
        ru: "В регистре нет записи c совпадающими значениями ключевых полей.",
        en: "There is no record with matching values of key fields in the register.",
    },
    L5Msg {
        key: "backend:IDS_ERR_RECORD_ACTIVE_NOT_CONGRUENT",
        ru: "Не совпадает активность записей",
        en: "The Active flags of the records do not match",
    },
    L5Msg {
        key: "backend:IDS_ERR_SEARCH_LIST_BEYOND_LIMITS",
        ru: "Выход за границу множества найденных объектов",
        en: "Beyond limits of found objects set",
    },
    L5Msg {
        key: "backend:IDS_ERR_SETTINGSSTORAGE_KEYTOOLONG",
        ru: "Длина значения параметра \"%s\" превышает максимально допустимое значение - %i (\"%s\").",
        en: "Length of the \"%s\" parameter value exceeds the maximum allowed size of %i (\"%s\").",
    },
    L5Msg {
        key: "backend:IDS_ERR_TRANSNOTACTIVE",
        ru: "Транзакция не активна",
        en: "Transaction is not active",
    },
    L5Msg {
        key: "backend:IDS_FIELD",
        ru: "Поле",
        en: "Field",
    },
    L5Msg {
        key: "backend:IDS_FIELD_VALUE_DISABLED_BY_SELECT_CONDITIONS",
        ru: "Значение поля не соответствует установленному отбору",
        en: "Field value does not match the filter selected",
    },
    L5Msg {
        key: "backend:IDS_IBERROR_DBSHARING",
        ru: "Ошибка разделенного доступа к базе данных",
        en: "Database shared access error",
    },
    L5Msg {
        key: "backend:IDS_LOCKMAN_FIELD_DISABLED_FOR_USER",
        ru: "У пространства блокировок %s поле %s недоступно для установки из прикладного кода конфигурации",
        en: "Lock namespace %s field %s not available to specify from configuration application code",
    },
    L5Msg {
        key: "backend:IDS_LOCKMAN_FIELD_NOT_FOUND",
        ru: "У пространства блокировок %s не существует поля с именем %s",
        en: "%s lock namespace does not have a field named %s",
    },
    L5Msg {
        key: "backend:IDS_LOCKMAN_WRONG_DSFIELD_NAME",
        ru: "Не найдено поле источника данных: %s",
        en: "Data source field not found: %s",
    },
    L5Msg {
        key: "backend:IDS_LOCKMAN_WRONG_TABLE_VALUES",
        ru: "Неверные значения типов полей : ",
        en: "Invalid field type values: ",
    },
    L5Msg {
        key: "backend:IDS_LOCKMAN_WRONG_VALUE_TYPE",
        ru: "Неверный тип значения: %s.%s",
        en: "Invalid value type: %s.%s",
    },
    L5Msg {
        key: "backend:IDS_PREDEFINEDOBJ_NOT_EXISTS",
        ru: "%s. Предопределенный элемент отсутствует в данных",
        en: "%s. The predefined item is not found in the infobase data",
    },
    L5Msg {
        key: "backend:IDS_PREDEFINED_ITEM_NOT_EXISTS",
        ru: "Предопределенный элемент не существует",
        en: "Predefined object does not exist",
    },
    L5Msg {
        key: "backend:IDS_PREDEFINED_ITEM_NOT_UNIQUE",
        ru: "Предопределенный элемент не уникален",
        en: "Predefined object is not unique",
    },
    L5Msg {
        key: "backend:IDS_RECORDLINENO_PRESENT",
        ru: "Номер строки",
        en: "Line number",
    },
    L5Msg {
        key: "backend:IDS_RS_VALUE_NOT_FILLED",
        ru: "Не заполнена колонка \"%1s\" в строке %2s",
        en: "\"%1s\" is required in row %2s.",
    },
    L5Msg {
        key: "backend:IDS_SDBLERR_REFSELFISNTUNIQUE",
        ru: "таблица %s.",
        en: "table %s.",
    },
    L5Msg {
        key: "backend:IDS_SDBLERR_WRONGSEPARATORS",
        ru: "Из текущего сеанса недопустимо использовать указанные значения разделителей.",
        en: "In the current session, it is not allowed to use the specified delimiter values.",
    },
    L5Msg {
        key: "backend:IDS_SDBLERR_WRONGSEPARATORSVALUES",
        ru: ", в то время как допустимым значением является ",
        en: ", while the valid value is ",
    },
    L5Msg {
        key: "backend:IDS_SESSIONPARAMS_MANAGER_TYPE_PRESENT",
        ru: "Параметры сеанса",
        en: "Session parameters",
    },
    L5Msg {
        key: "backend:IDS_SESSION_PARAM_NOT_INITIALIZED",
        ru: "Попытка получения неинициализированного значения параметра сеанса",
        en: "Attempt to obtain an uninitialized value of session parameter",
    },
    L5Msg {
        key: "backend:IDS_TP_NOT_FILLED",
        ru: "Не введено ни одной строки в список \"%s\"",
        en: "No rows entered into the list \"%s\"",
    },
    L5Msg {
        key: "backend:IDS_TP_VALUE_NOT_FILLED",
        ru: "Не заполнена колонка \"%1s\" в строке %2s списка \"%3s\"",
        en: "\"%1s\" is required in row %2s of the \"%3s\" list.",
    },
    L5Msg {
        key: "backend:IDS_TYPE_PRESENTATION_MDCONTEXT",
        ru: "Объект метаданных",
        en: "Metadata object",
    },
    L5Msg {
        key: "backend:IDS_TYPE_PRESENTATION_OBJECTPROPERTY",
        ru: "Перечислимое свойство объектов метаданных",
        en: "Metadata object enumerated property",
    },
    L5Msg {
        key: "backend:IDS_VALUE_NOT_FILLED",
        ru: "Поле \"%s\" не заполнено",
        en: "\"%s\" is a required field.",
    },
    L5Msg {
        key: "basic:IDS_ACCUMREG_LIST_TYPE_PRESENT",
        ru: "Регистр накопления список",
        en: "Accumulation register List",
    },
    L5Msg {
        key: "basic:IDS_ACCUMREG_MANAGER_TYPE_PRESENT",
        ru: "Регистр накопления менеджер",
        en: "Accumulation register Manager",
    },
    L5Msg {
        key: "basic:IDS_ACCUMREG_RECORDKEY_TYPE_PRESENT",
        ru: "Регистр накопления ключ записи",
        en: "Accumulation register Record key",
    },
    L5Msg {
        key: "basic:IDS_ACCUMREG_RECORDSET_TYPE_PRESENT",
        ru: "Регистр накопления набор записей",
        en: "Accumulation register Record set",
    },
    L5Msg {
        key: "basic:IDS_ACCUMREG_RECORD_TYPE_PRESENT",
        ru: "Регистр накопления запись",
        en: "Accumulation register Record",
    },
    L5Msg {
        key: "basic:IDS_ACCUMREG_SEL_TYPE_PRESENT",
        ru: "Регистр накопления выборка",
        en: "Accumulation register Selected data",
    },
    L5Msg {
        key: "basic:IDS_CANT_PROCEE_FOR_NON_HIERACICAL",
        ru: "Операция не может быть выполнена для неиерархического справочника.",
        en: "Operation cannot be performed for non-hierarchical catalog.",
    },
    L5Msg {
        key: "basic:IDS_CHRC_NOTSUBSET_CHRC_TYPE",
        ru: "Тип не является подмножеством типа значений плана видов характеристик",
        en: "Type is not a subset of chart of characteristic types type",
    },
    L5Msg {
        key: "basic:IDS_CHRC_NOT_MULTILEVEL",
        ru: "План видов характеристик не многоуровневый",
        en: "Chart of characteristic types does not have multiple levels",
    },
    L5Msg {
        key: "basic:IDS_CONST_MANAGER_TYPE_PRESENT",
        ru: "Константа менеджер",
        en: "Constant Manager",
    },
    L5Msg {
        key: "basic:IDS_CONST_OBJ_CANTSAVE",
        ru: "Не удалось записать",
        en: "Failed to save",
    },
    L5Msg {
        key: "basic:IDS_CONST_VALUEKEY_TYPE_PRESENT",
        ru: "Константа ключ значения",
        en: "Constant key value",
    },
    L5Msg {
        key: "basic:IDS_CONST_VALUEMANAGER_TYPE_PRESENT",
        ru: "Константа менеджер значения",
        en: "Constant value manager",
    },
    L5Msg {
        key: "basic:IDS_DOCJOURNAL_LIST_TYPE_PRESENT",
        ru: "Журнал документов список",
        en: "Document journal List",
    },
    L5Msg {
        key: "basic:IDS_DOCJOURNAL_MANAGER_TYPE_PRESENT",
        ru: "Журнал документов менеджер",
        en: "Document journal Manager",
    },
    L5Msg {
        key: "basic:IDS_DOCJOURNAL_SEL_TYPE_PRESENT",
        ru: "Журнал документов выборка",
        en: "Document journal Selected data",
    },
    L5Msg {
        key: "basic:IDS_DOCOBJERROR_CANTPOSTOPERATIONAL",
        ru: "Дата документа не соответствует текущей дате или дате последнего оперативно проведенного документа!\nДокумент не может быть проведен оперативно.",
        en: "The document date doesn't match today's date or the date of the last document posted in real-time mode.\nThe document cannot be posted in real-time.",
    },
    L5Msg {
        key: "basic:IDS_DOCOBJERROR_DATEISEMPTY",
        ru: "Значение поля \"%s\" не может быть пустой датой",
        en: "\"%s\"Field value cannot be an empty date",
    },
    L5Msg {
        key: "basic:IDS_DOCOBJERROR_MARKPOSTED",
        ru: "Проведенный документ не может быть помечен на удаление!",
        en: "A posted document cannot be marked for deletion!",
    },
    L5Msg {
        key: "basic:IDS_DOCOBJERROR_POSTMARKED",
        ru: "Помеченный на удаление документ не может быть проведен!",
        en: "A document marked for deletion cannot be posted!",
    },
    L5Msg {
        key: "basic:IDS_DOCUMENT_LIST_TYPE_PRESENT",
        ru: "Документ список",
        en: "Document List",
    },
    L5Msg {
        key: "basic:IDS_DOCUMENT_MANAGER_TYPE_PRESENT",
        ru: "Документ менеджер",
        en: "Document Manager",
    },
    L5Msg {
        key: "basic:IDS_DOCUMENT_NOT_SELECTED",
        ru: "Документ не выбран",
        en: "No document selected",
    },
    L5Msg {
        key: "basic:IDS_DOCUMENT_OBJECT_TYPE_PRESENT",
        ru: "Документ объект",
        en: "Document Object",
    },
    L5Msg {
        key: "basic:IDS_DOCUMENT_REF_TYPE_PRESENT",
        ru: "Документ ссылка",
        en: "Document Ref",
    },
    L5Msg {
        key: "basic:IDS_DOCUMENT_SEL_TYPE_PRESENT",
        ru: "Документ выборка",
        en: "Document Selected data",
    },
    L5Msg {
        key: "basic:IDS_DOCUMENT_TABULARPARTROW_TYPE_PRESENT",
        ru: "Документ табличная часть строка",
        en: "Document Tabular section Row",
    },
    L5Msg {
        key: "basic:IDS_DOCUMENT_TABULARPART_TYPE_PRESENT",
        ru: "Документ табличная часть",
        en: "Document Tabular section",
    },
    L5Msg {
        key: "basic:IDS_DOC_POSTING_DISABLED",
        ru: "Для данного документа возможность проведения отключена.",
        en: "Posting disabled for this document.",
    },
    L5Msg {
        key: "basic:IDS_ELEMENT_NOT_SELECTED",
        ru: "Элемент не выбран!",
        en: "No element selected!",
    },
    L5Msg {
        key: "basic:IDS_ENUM_LIST_TYPE_PRESENT",
        ru: "Перечисление список",
        en: "Enumeration list",
    },
    L5Msg {
        key: "basic:IDS_ENUM_MANAGER_TYPE_PRESENT",
        ru: "Перечисление менеджер",
        en: "Enumeration Manager",
    },
    L5Msg {
        key: "basic:IDS_ENUM_REF_TYPE_PRESENT",
        ru: "Перечисление ссылка",
        en: "Enumeration Ref",
    },
    L5Msg {
        key: "basic:IDS_INFOREG_CANTSAVE",
        ru: "Не удалось записать",
        en: "Failed to save",
    },
    L5Msg {
        key: "basic:IDS_INFOREG_LIST_TYPE_PRESENT",
        ru: "Регистр сведений список",
        en: "Information register List",
    },
    L5Msg {
        key: "basic:IDS_INFOREG_MANAGER_TYPE_PRESENT",
        ru: "Регистр сведений менеджер",
        en: "Information register Manager",
    },
    L5Msg {
        key: "basic:IDS_INFOREG_MDCLASS",
        ru: "Регистр сведений",
        en: "Information register",
    },
    L5Msg {
        key: "basic:IDS_INFOREG_RECORDKEY_TYPE_PRESENT",
        ru: "Регистр сведений ключ записи",
        en: "Information register Record key",
    },
    L5Msg {
        key: "basic:IDS_INFOREG_RECORDMANAGER_TYPE_PRESENT",
        ru: "Регистр сведений менеджер записи",
        en: "Information register Record manager",
    },
    L5Msg {
        key: "basic:IDS_INFOREG_RECORDSET_TYPE_PRESENT",
        ru: "Регистр сведений набор записей",
        en: "Information register Record set",
    },
    L5Msg {
        key: "basic:IDS_INFOREG_RECORD_TYPE_PRESENT",
        ru: "Регистр сведений запись",
        en: "Information register Record",
    },
    L5Msg {
        key: "basic:IDS_INFOREG_SEL_TYPE_PRESENT",
        ru: "Регистр сведений выборка",
        en: "Information register Selected data",
    },
    L5Msg {
        key: "basic:IDS_INVALID_OPERATION_FOR_BALANCES_REGISTER",
        ru: "Для регистра типа остатки данная операция недоступна!",
        en: "For balance type register this operation is not available!",
    },
    L5Msg {
        key: "basic:IDS_METHOD_INVALID_IN_TOTALS_MODE",
        ru: "Использование метода в режиме \"Итоги\" запрещено.",
        en: "Cannot use the method in the Totals mode.",
    },
    L5Msg {
        key: "basic:IDS_PLANOFCHARACTERISTICKIND_LIST_TYPE_PRESENT",
        ru: "План видов характеристик список",
        en: "Chart of characteristic types List",
    },
    L5Msg {
        key: "basic:IDS_PLANOFCHARACTERISTICKIND_MANAGER_TYPE_PRESENT",
        ru: "План видов характеристик менеджер",
        en: "Chart of characteristic types Manager",
    },
    L5Msg {
        key: "basic:IDS_PLANOFCHARACTERISTICKIND_OBJECT_TYPE_PRESENT",
        ru: "План видов характеристик объект",
        en: "Chart of characteristic types Object",
    },
    L5Msg {
        key: "basic:IDS_PLANOFCHARACTERISTICKIND_REF_TYPE_PRESENT",
        ru: "План видов характеристик ссылка",
        en: "Chart of characteristic types Ref",
    },
    L5Msg {
        key: "basic:IDS_PLANOFCHARACTERISTICKIND_SEL_TYPE_PRESENT",
        ru: "План видов характеристик выборка",
        en: "Chart of characteristic types Selected data",
    },
    L5Msg {
        key: "basic:IDS_PLANOFCHARACTERISTICKIND_TABULARPARTROW_TYPE_PRESENT",
        ru: "План видов характеристик табличная часть строка",
        en: "Chart of characteristic types Tabular section Row",
    },
    L5Msg {
        key: "basic:IDS_PLANOFCHARACTERISTICKIND_TABULARPART_TYPE_PRESENT",
        ru: "План видов характеристик табличная часть",
        en: "Chart of characteristic types Tabular section",
    },
    L5Msg {
        key: "basic:IDS_PROCESSING_MANAGER_TYPE_PRESENT",
        ru: "Обработка менеджер",
        en: "Data processor Manager",
    },
    L5Msg {
        key: "basic:IDS_PROCESSING_OBJECT_TYPE_PRESENT",
        ru: "Обработка объект",
        en: "Data processor Object",
    },
    L5Msg {
        key: "basic:IDS_PROCESSING_TABULARPARTROW_TYPE_PRESENT",
        ru: "Обработка табличная часть строка",
        en: "Data processor Tabular section Row",
    },
    L5Msg {
        key: "basic:IDS_PROCESSING_TABULARPART_TYPE_PRESENT",
        ru: "Обработка табличная часть",
        en: "Data processor Tabular section",
    },
    L5Msg {
        key: "basic:IDS_PROPERTY_NOT_FOR_FOLDER",
        ru: "Реквизит недоступен для группы",
        en: "Attribute doesn't exist for folder",
    },
    L5Msg {
        key: "basic:IDS_REFERENCES_OBJECT_TYPE_PRESENT",
        ru: "Справочник объект",
        en: "Catalog Object",
    },
    L5Msg {
        key: "basic:IDS_REFERENCE_CANTDELETE",
        ru: "Не удалось удалить",
        en: "Failed to delete",
    },
    L5Msg {
        key: "basic:IDS_REFERENCE_CANTPOSTING",
        ru: "Не удалось провести",
        en: "Failed to post",
    },
    L5Msg {
        key: "basic:IDS_REFERENCE_CANTSAVE",
        ru: "Не удалось записать",
        en: "Failed to save",
    },
    L5Msg {
        key: "basic:IDS_REFERENCE_CANTUNPOSTING",
        ru: "Не удалось сделать непроведенным",
        en: "Failed to un-post",
    },
    L5Msg {
        key: "basic:IDS_REFERENCE_CANT_CONSIST_FOLDERS",
        ru: "Данный справочник не может содержать группы!",
        en: "This catalog cannot contain groups!",
    },
    L5Msg {
        key: "basic:IDS_REFERENCE_HAVE_NOT_OWNER",
        ru: "Справочник не имеет владельца",
        en: "Catalog does not have owner",
    },
    L5Msg {
        key: "basic:IDS_REFERENCE_LIST_TYPE_PRESENT",
        ru: "Справочник список",
        en: "Catalog List",
    },
    L5Msg {
        key: "basic:IDS_REFERENCE_MANAGER_TYPE_PRESENT",
        ru: "Справочник менеджер",
        en: "Catalog Manager",
    },
    L5Msg {
        key: "basic:IDS_REFERENCE_NOT_MULTILEVEL",
        ru: "Справочник не многоуровневый",
        en: "Catalog does not have multiple levels",
    },
    L5Msg {
        key: "basic:IDS_REFERENCE_REF_TYPE_PRESENT",
        ru: "Справочник ссылка",
        en: "Catalog Ref",
    },
    L5Msg {
        key: "basic:IDS_REFERENCE_SEL_TYPE_PRESENT",
        ru: "Справочник выборка",
        en: "Catalog Selected data",
    },
    L5Msg {
        key: "basic:IDS_REFERENCE_TABULARPARTROW_TYPE_PRESENT",
        ru: "Справочник табличная часть строка",
        en: "Catalog Tabular section Row",
    },
    L5Msg {
        key: "basic:IDS_REFERENCE_TABULARPART_TYPE_PRESENT",
        ru: "Справочник табличная часть",
        en: "Catalog Tabular section",
    },
    L5Msg {
        key: "basic:IDS_REFOBJERROR_CODENOTUNIQUE",
        ru: "Значение \"%s\" поля \"%s\" не уникально",
        en: "The value \"%s\" of the field \"%s\" is not unique",
    },
    L5Msg {
        key: "basic:IDS_REFOBJERROR_EMPTYOWNER",
        ru: "Значение поля \"%s\" не заполнено или заполнено неверно",
        en: "The \"%s\" field is blank or has an invalid value",
    },
    L5Msg {
        key: "basic:IDS_REFOBJERROR_LEVELSLIMIT",
        ru: "Превышено количество уровней!",
        en: "Level limit exceeded!",
    },
    L5Msg {
        key: "basic:IDS_REFOBJERROR_LEVELSLOOP",
        ru: "Зацикливание уровней!",
        en: "Levels loop!",
    },
    L5Msg {
        key: "basic:IDS_REFOBJERROR_PARENTMUSTBEFOLDER",
        ru: "Значение поля \"%s\" должно быть группой",
        en: "\"%s\" field value should be a folder",
    },
    L5Msg {
        key: "basic:IDS_REPORT_MANAGER_TYPE_PRESENT",
        ru: "Отчет менеджер",
        en: "Report Manager",
    },
    L5Msg {
        key: "basic:IDS_REPORT_OBJECT_TYPE_PRESENT",
        ru: "Отчет объект",
        en: "Report Object",
    },
    L5Msg {
        key: "basic:IDS_REPORT_TABULARPARTROW_TYPE_PRESENT",
        ru: "Отчет табличная часть строка",
        en: "Report Tabular section Row",
    },
    L5Msg {
        key: "basic:IDS_REPORT_TABULARPART_TYPE_PRESENT",
        ru: "Отчет табличная часть",
        en: "Report Tabular section",
    },
    L5Msg {
        key: "basic:IDS_SEQUENCE_MANAGER_TYPE_PRESENT",
        ru: "Последовательность менеджер",
        en: "Sequence Manager",
    },
    L5Msg {
        key: "basic:IDS_SEQUENCE_MDCLASS",
        ru: "Последовательность",
        en: "Sequence",
    },
    L5Msg {
        key: "basic:IDS_SEQUENCE_RECORDSET_TYPE_PRESENT",
        ru: "Последовательность набор записей",
        en: "Sequence Record set",
    },
    L5Msg {
        key: "basic:IDS_SEQUENCE_RECORD_TYPE_PRESENT",
        ru: "Последвательность запись",
        en: "Sequence Record",
    },
    L5Msg {
        key: "basic:IDS_USE_AGGREGATES_SWITCH_OFF",
        ru: "Использование агрегатов выключено.",
        en: "Use of aggregates is enabled.",
    },
    L5Msg {
        key: "basic:IDS_WRONG_PARAMETER_FLDNAME",
        ru: "Неверно указан реквизит",
        en: "Attribute specified incorrectly",
    },
    L5Msg {
        key: "bp:IDS_BPPROCESSROUTEPOINT_REF_TYPE_PRESENT",
        ru: "Точка маршрута бизнес-процесса ссылка",
        en: "Business process route point Reference",
    },
    L5Msg {
        key: "bp:IDS_BPPROCESS_LIST_TYPE_PRESENT",
        ru: "Бизнес-процесс список",
        en: "Business process List",
    },
    L5Msg {
        key: "bp:IDS_BPPROCESS_MANAGER_TYPE_PRESENT",
        ru: "Бизнес-процесс менеджер",
        en: "Business process Manager",
    },
    L5Msg {
        key: "bp:IDS_BPPROCESS_OBJECT_TYPE_PRESENT",
        ru: "Бизнес-процесс объект",
        en: "Business process Object",
    },
    L5Msg {
        key: "bp:IDS_BPPROCESS_REF_TYPE_PRESENT",
        ru: "Бизнес-процесс ссылка",
        en: "Business process Ref",
    },
    L5Msg {
        key: "bp:IDS_BPPROCESS_SEL_TYPE_PRESENT",
        ru: "Бизнес-процесс выборка",
        en: "Business process Selected data",
    },
    L5Msg {
        key: "bp:IDS_BPPROCESS_TABULARPARTROW_TYPE_PRESENT",
        ru: "Бизнес-процесс табличная часть строка",
        en: "Business process Tabular section Row",
    },
    L5Msg {
        key: "bp:IDS_BPPROCESS_TABULARPART_TYPE_PRESENT",
        ru: "Бизнес-процесс табличная часть",
        en: "Business process Tabular section",
    },
    L5Msg {
        key: "bp:IDS_BPTASK_LIST_TYPE_PRESENT",
        ru: "Задача список",
        en: "Task List",
    },
    L5Msg {
        key: "bp:IDS_BPTASK_MANAGER_TYPE_PRESENT",
        ru: "Задача менеджер",
        en: "Task Manager",
    },
    L5Msg {
        key: "bp:IDS_BPTASK_OBJECT_TYPE_PRESENT",
        ru: "Задача объект",
        en: "Task Object",
    },
    L5Msg {
        key: "bp:IDS_BPTASK_REF_TYPE_PRESENT",
        ru: "Задача ссылка",
        en: "Task Ref",
    },
    L5Msg {
        key: "bp:IDS_BPTASK_SEL_TYPE_PRESENT",
        ru: "Задача выборка",
        en: "Task Selected data",
    },
    L5Msg {
        key: "bp:IDS_BPTASK_TABULARPARTROW_TYPE_PRESENT",
        ru: "Задача табличная часть строка",
        en: "Task Tabular section Row",
    },
    L5Msg {
        key: "bp:IDS_BPTASK_TABULARPART_TYPE_PRESENT",
        ru: "Задача табличная часть",
        en: "Task Tabular section",
    },
    L5Msg {
        key: "calc:IDS_CALCKIND_BASECKTABULARPARTROW_TYPE_PRESENT",
        ru: "Базовые виды расчета строка",
        en: "Baseline calculation types Row",
    },
    L5Msg {
        key: "calc:IDS_CALCKIND_BASECKTABULARPART_TYPE_PRESENT",
        ru: "Базовые виды расчета",
        en: "Baseline calculation types",
    },
    L5Msg {
        key: "calc:IDS_CALCKIND_DISPLCKTABULARPARTROW_TYPE_PRESENT",
        ru: "Вытесняющие виды расчета строка",
        en: "Overriding calculation types Row",
    },
    L5Msg {
        key: "calc:IDS_CALCKIND_DISPLCKTABULARPART_TYPE_PRESENT",
        ru: "Вытесняющие виды расчета",
        en: "Overriding calculation types",
    },
    L5Msg {
        key: "calc:IDS_CALCKIND_LEADINGCKTABULARPARTROW_TYPE_PRESENT",
        ru: "Ведущие виды расчета строка",
        en: "Primary calculation types Row",
    },
    L5Msg {
        key: "calc:IDS_CALCKIND_LEADINGCKTABULARPART_TYPE_PRESENT",
        ru: "Ведущие виды расчета",
        en: "Primary calculation types",
    },
    L5Msg {
        key: "calc:IDS_CALCKIND_LIST_TYPE_PRESENT",
        ru: "План видов расчета список",
        en: "Chart of calculation types List",
    },
    L5Msg {
        key: "calc:IDS_CALCKIND_MANAGER_TYPE_PRESENT",
        ru: "План видов расчета менеджер",
        en: "Chart of calculation types Manager",
    },
    L5Msg {
        key: "calc:IDS_CALCKIND_OBJ_TYPE_PRESENT",
        ru: "План видов расчета объект",
        en: "Chart of calculation types Object",
    },
    L5Msg {
        key: "calc:IDS_CALCKIND_REF_TYPE_PRESENT",
        ru: "План видов расчета ссылка",
        en: "Chart of calculation types Ref",
    },
    L5Msg {
        key: "calc:IDS_CALCKIND_SEL_TYPE_PRESENT",
        ru: "План видов расчета выборка",
        en: "Chart of calculation types Selected data",
    },
    L5Msg {
        key: "calc:IDS_CALCKIND_TABULARPARTROW_TYPE_PRESENT",
        ru: "План видов расчета табличная часть строка",
        en: "Chart of calculation types Tabular section Row",
    },
    L5Msg {
        key: "calc:IDS_CALCKIND_TABULARPART_TYPE_PRESENT",
        ru: "План видов расчета табличная часть",
        en: "Chart of calculation types Tabular section",
    },
    L5Msg {
        key: "calc:IDS_CALCREG_LIST_TYPE_PRESENT",
        ru: "Регистр расчета список",
        en: "Calculation register List",
    },
    L5Msg {
        key: "calc:IDS_CALCREG_MANAGER_TYPE_PRESENT",
        ru: "Регистр расчета менеджер",
        en: "Calculation register Manager",
    },
    L5Msg {
        key: "calc:IDS_CALCREG_RECCALCSMANAGER_TYPE_PRESENT",
        ru: "Регистр расчета перерасчеты",
        en: "Calculation register Recalculations",
    },
    L5Msg {
        key: "calc:IDS_CALCREG_RECORDKEY_TYPE_PRESENT",
        ru: "Регистр расчета ключ записи",
        en: "Calculation register Record key",
    },
    L5Msg {
        key: "calc:IDS_CALCREG_RECORDSET_TYPE_PRESENT",
        ru: "Регистр расчета набор записей",
        en: "Calculation register Record set",
    },
    L5Msg {
        key: "calc:IDS_CALCREG_RECORD_TYPE_PRESENT",
        ru: "Регистр расчета запись",
        en: "Calculation register Record",
    },
    L5Msg {
        key: "calc:IDS_CALCREG_SEL_TYPE_PRESENT",
        ru: "Регистр расчета выборка",
        en: "Calculation register Selected data",
    },
    L5Msg {
        key: "core85:IDS_ERROR_SAFEMODE",
        ru: "Установлен безопасный режим. Выполнение операции запрещено",
        en: "The operation is not allowed because the application is running in safe mode.",
    },
    L5Msg {
        key: "core85:IDS_LISTSTREAMERROR",
        ru: "Ошибка формата потока",
        en: "Stream format error",
    },
    L5Msg {
        key: "core85:IDS_PARAMETER_N_TYPE_MISMATCH",
        ru: "Несоответствие типов (параметр номер '%d')",
        en: "Type mismatch (parameter number '%d')",
    },
    L5Msg {
        key: "core85:IDS_PARAMETER_N_VALUE_MISMATCH",
        ru: "Недопустимое значение параметра (параметр номер '%d')",
        en: "Invalid parameter value (parameter number '%d')",
    },
    L5Msg {
        key: "core85:IDS_PROPERTY_TYPE_MISMATCH",
        ru: "Несоответствие типов",
        en: "Type mismatch",
    },
    L5Msg {
        key: "frame:IDS_OBJECT_NOT_CHOSEN",
        ru: "Объект не выбран",
        en: "Object not selected",
    },
    L5Msg {
        key: "frntend:IDS_ERR_PREDEFINEDVALUE_NOTFOUND",
        ru: "Предопределенное значение \"%s\" не найдено.",
        en: "Predefined value \"%s\" not found.",
    },
    L5Msg {
        key: "mngcore:IDS_ERR_SETTINGSSTORAGE_BADKEY",
        ru: "Недопустимые параметры сохранения настроек",
        en: "Invalid settings saving parameters",
    },
    L5Msg {
        key: "mngcore:IDS_ERR_SETTINGSSTORAGE_BADSETTINGSFORMAT",
        ru: "Ошибка формата объекта настроек",
        en: "Setup object format error",
    },
    L5Msg {
        key: "mngcore:IDS_ERR_SETTINGSSTORAGE_RANGE",
        ru: "Выход за пределы выборки",
        en: "Out of dataset",
    },
    L5Msg {
        key: "mngcore:IDS_ERR_SETTINGSSTORAGE_STORAGEDOESNTSUPPORTDEFAULTSETTINGS",
        ru: "Настройки по умолчанию не поддерживаются данным хранилищем",
        en: "The default settings are not supported by this storage",
    },
    L5Msg {
        key: "rserver:IDS_ERROR_CONFLOCKED4",
        ru: "начат: %s в %s",
        en: "started: %s at %s",
    },
    L5Msg {
        key: "rserver:IDS_ERROR_CONFLOCKED6",
        ru: "приложение: ",
        en: "application: ",
    },
    L5Msg {
        key: "rserver:IDS_ERROR_CONFLOCKED8",
        ru: "и еще %d сеансов",
        en: "and %d more sessions",
    },
    L5Msg {
        key: "rserver:IDS_ERROR_IBLOCKED4",
        ru: "компьютер: ",
        en: "computer: ",
    },
    L5Msg {
        key: "xml2:IDS_XMLERR_DATACONVERSION",
        ru: "Ошибка преобразования данных XML",
        en: "Error transforming XML data",
    },
];

pub mod keys {
    pub const AGG_BALANCE_REGISTER: &str = "basic:IDS_INVALID_OPERATION_FOR_BALANCES_REGISTER";
    pub const AGG_IN_TOTALS_MODE: &str = "basic:IDS_METHOD_INVALID_IN_TOTALS_MODE";
    pub const AGG_USE_OFF: &str = "basic:IDS_USE_AGGREGATES_SWITCH_OFF";
    pub const ATTRIBUTE_NOT_FOR_FOLDER: &str = "basic:IDS_PROPERTY_NOT_FOR_FOLDER";
    pub const BAD_LOCK_NAMESPACE: &str = "backend:IDS_BADLOCKNAMESPACE";
    pub const CANT_GET_NEW_REF: &str = "backend:IDS_CANT_GET_NEWOBJECTREF";
    pub const CANT_ORDER_BY_THIS_FIELD: &str = "backend:IDS_CANT_ORDER_BY_THIS_FIELD";
    pub const CANT_SET_NEW_REF: &str = "backend:IDS_CANT_SET_NEWOBJECTREF";
    pub const CATALOG_HAS_NO_FOLDERS: &str = "basic:IDS_REFERENCE_CANT_CONSIST_FOLDERS";
    pub const CATALOG_HAS_NO_OWNER: &str = "basic:IDS_REFERENCE_HAVE_NOT_OWNER";
    pub const CATALOG_NOT_MULTILEVEL: &str = "basic:IDS_REFERENCE_NOT_MULTILEVEL";
    pub const CHART_NOT_MULTILEVEL: &str = "basic:IDS_CHRC_NOT_MULTILEVEL";
    pub const CHART_TYPE_NOT_SUBSET: &str = "basic:IDS_CHRC_NOTSUBSET_CHRC_TYPE";
    pub const CODE_NOT_UNIQUE: &str = "basic:IDS_REFOBJERROR_CODENOTUNIQUE";
    pub const CONST_CANT_SAVE: &str = "basic:IDS_CONST_OBJ_CANTSAVE";
    pub const DATALOCK_OUTSIDE_TRANSACTION: &str =
        "backend:IDS_DATALOCK_CAN_USE_ONLY_IN_TRANSACTION";
    pub const DATALOCK_SOURCE_FIELD_NOT_FOUND: &str = "backend:IDS_LOCKMAN_WRONG_DSFIELD_NAME";
    pub const DATA_FILL_ERROR: &str = "backend:IDS_DBERROR_DATA_FILL_ERROR";
    pub const DB_ACCESS: &str = "backend:IDS_DBERROR_ACCESS";
    pub const DB_LOCKED: &str = "backend:IDS_ERROR_DBLOCKED1";
    pub const DB_LOCKED_APPLICATION: &str = "rserver:IDS_ERROR_CONFLOCKED6";
    pub const DB_LOCKED_COMPUTER: &str = "rserver:IDS_ERROR_IBLOCKED4";
    pub const DB_LOCKED_MORE: &str = "rserver:IDS_ERROR_CONFLOCKED8";
    pub const DB_LOCKED_STARTED: &str = "rserver:IDS_ERROR_CONFLOCKED4";
    pub const DB_LOCKING: &str = "backend:IDS_DBERROR_LOCKING";
    pub const DB_OBJECT_NOT_FOUND: &str = "backend:IDS_DBOBJECT_NOTFOUND";
    pub const DB_SHARING_ERROR: &str = "backend:IDS_IBERROR_DBSHARING";
    pub const DOCOBJ_CANT_POST_OPERATIONAL: &str = "basic:IDS_DOCOBJERROR_CANTPOSTOPERATIONAL";
    pub const DOCUMENT_NOT_SELECTED: &str = "basic:IDS_DOCUMENT_NOT_SELECTED";
    pub const DOC_DATE_EMPTY: &str = "basic:IDS_DOCOBJERROR_DATEISEMPTY";
    pub const DOC_MARK_POSTED: &str = "basic:IDS_DOCOBJERROR_MARKPOSTED";
    pub const DOC_POSTING_DISABLED: &str = "basic:IDS_DOC_POSTING_DISABLED";
    pub const DOC_POST_MARKED: &str = "basic:IDS_DOCOBJERROR_POSTMARKED";
    pub const ELEMENT_NOT_SELECTED: &str = "basic:IDS_ELEMENT_NOT_SELECTED";
    pub const EMPTY_PERIOD: &str = "backend:IDS_ERROR_EMPTY_PERIOD";
    pub const EMPTY_SEARCH_STRING: &str = "backend:IDS_EMPTY_SEARCH_STRING";
    pub const ENUMERATED_PROPERTY_TYPE: &str = "backend:IDS_TYPE_PRESENTATION_OBJECTPROPERTY";
    pub const EVENTLOG_COLUMN_NAME: &str = "backend:IDS_CONTEXT_EVENTLOG_COLUMNNAME_ERROR";
    pub const FIELD_EMPTY: &str = "backend:IDS_ERROR_EMPTY_FIELD";
    pub const FIELD_WORD: &str = "backend:IDS_FIELD";
    pub const HANDLER_FAILED: &str = "backend:IDS_DBOBJERROR_CALLBACK";
    pub const INFOREG_CANT_SAVE: &str = "basic:IDS_INFOREG_CANTSAVE";
    pub const INFOREG_CLASS: &str = "basic:IDS_INFOREG_MDCLASS";
    pub const INVALID_PROPERTY_NAME: &str = "backend:IDS_ERR_INVALID_PROPERTY_NAME";
    pub const LEVELS_LIMIT: &str = "basic:IDS_REFOBJERROR_LEVELSLIMIT";
    pub const LEVELS_LOOP: &str = "basic:IDS_REFOBJERROR_LEVELSLOOP";
    pub const LIST_STREAM_ERROR: &str = "core85:IDS_LISTSTREAMERROR";
    pub const LOAD_INCOMPATIBLE: &str = "backend:IDS_DBERROR_LOADINCOMPATIBLE";
    pub const LOCK_FIELD_DISABLED: &str = "backend:IDS_LOCKMAN_FIELD_DISABLED_FOR_USER";
    pub const LOCK_FIELD_NOT_FOUND: &str = "backend:IDS_LOCKMAN_FIELD_NOT_FOUND";
    pub const LOCK_WRONG_TABLE_VALUES: &str = "backend:IDS_LOCKMAN_WRONG_TABLE_VALUES";
    pub const LOCK_WRONG_VALUE_TYPE: &str = "backend:IDS_LOCKMAN_WRONG_VALUE_TYPE";
    pub const MD_OBJECT_TYPE: &str = "backend:IDS_TYPE_PRESENTATION_MDCONTEXT";
    pub const NON_HIERARCHICAL: &str = "basic:IDS_CANT_PROCEE_FOR_NON_HIERACICAL";
    pub const NOT_EXCLUSIVE_MODE: &str = "backend:IDS_ERR_NOTEXCLUSIVEMODE";
    pub const NO_CORRESPONDING_RECORD: &str = "backend:IDS_ERR_NO_CORRESPONDING_RECORD";
    pub const NO_RECORDER_FILTER: &str = "backend:IDS_ERR_NOT_SET_SELECT_CONDITION_BY_RECORDER";
    pub const OBJECT_LOCKED: &str = "backend:IDS_ERROR_OBJLOCKED0";
    pub const OBJECT_LOCKED_APPLICATION: &str = "backend:IDS_ERROR_OBJLOCKED6";
    pub const OBJECT_LOCKED_COMPUTER: &str = "backend:IDS_ERROR_OBJLOCKED1";
    pub const OBJECT_LOCKED_SESSION: &str = "backend:IDS_ERROR_OBJLOCKED3";
    pub const OBJECT_LOCKED_STARTED: &str = "backend:IDS_ERROR_OBJLOCKED4";
    pub const OBJECT_LOCKED_USER: &str = "backend:IDS_ERROR_OBJLOCKED2";
    pub const OBJECT_MODIFIED: &str = "backend:IDS_DBOBJERROR_MODIFIED";
    pub const OBJECT_NOT_CHOSEN: &str = "frame:IDS_OBJECT_NOT_CHOSEN";
    pub const OBJECT_VERSION_MISMATCH: &str = "backend:IDS_DBOBJERROR_VERSION";
    pub const OWNER_EMPTY: &str = "basic:IDS_REFOBJERROR_EMPTYOWNER";
    pub const PARAMETER_TYPE_MISMATCH: &str = "core85:IDS_PARAMETER_N_TYPE_MISMATCH";
    pub const PARAMETER_VALUE_MISMATCH: &str = "core85:IDS_PARAMETER_N_VALUE_MISMATCH";
    pub const PARENT_MUST_BE_FOLDER: &str = "basic:IDS_REFOBJERROR_PARENTMUSTBEFOLDER";
    pub const PREDEFINED_ITEM_NOT_EXISTS: &str = "backend:IDS_PREDEFINED_ITEM_NOT_EXISTS";
    pub const PREDEFINED_ITEM_NOT_UNIQUE: &str = "backend:IDS_PREDEFINED_ITEM_NOT_UNIQUE";
    pub const PREDEFINED_NOT_IN_DATA: &str = "backend:IDS_PREDEFINEDOBJ_NOT_EXISTS";
    pub const PREDEFINED_VALUE_NOT_FOUND: &str = "frntend:IDS_ERR_PREDEFINEDVALUE_NOTFOUND";
    pub const PRES_ACCOUNTINGREGISTER_EXTDIMENSIONS: &str =
        "accnt:IDS_ACCNTREG_EXTDIMCOLLECTION_TYPE_PRESENT";
    pub const PRES_ACCOUNTINGREGISTER_LIST: &str = "accnt:IDS_ACCNTREG_LIST_TYPE_PRESENT";
    pub const PRES_ACCOUNTINGREGISTER_MANAGER: &str = "accnt:IDS_ACCNTREG_MANAGER_TYPE_PRESENT";
    pub const PRES_ACCOUNTINGREGISTER_RECORD: &str = "accnt:IDS_ACCNTREG_RECORD_TYPE_PRESENT";
    pub const PRES_ACCOUNTINGREGISTER_RECORDKEY: &str = "accnt:IDS_ACCNTREG_RECORDKEY_TYPE_PRESENT";
    pub const PRES_ACCOUNTINGREGISTER_RECORDSET: &str = "accnt:IDS_ACCNTREG_RECORDSET_TYPE_PRESENT";
    pub const PRES_ACCOUNTINGREGISTER_SELECTION: &str = "accnt:IDS_ACCNTREG_SEL_TYPE_PRESENT";
    pub const PRES_ACCUMULATIONREGISTER_LIST: &str = "basic:IDS_ACCUMREG_LIST_TYPE_PRESENT";
    pub const PRES_ACCUMULATIONREGISTER_MANAGER: &str = "basic:IDS_ACCUMREG_MANAGER_TYPE_PRESENT";
    pub const PRES_ACCUMULATIONREGISTER_RECORD: &str = "basic:IDS_ACCUMREG_RECORD_TYPE_PRESENT";
    pub const PRES_ACCUMULATIONREGISTER_RECORDKEY: &str =
        "basic:IDS_ACCUMREG_RECORDKEY_TYPE_PRESENT";
    pub const PRES_ACCUMULATIONREGISTER_RECORDSET: &str =
        "basic:IDS_ACCUMREG_RECORDSET_TYPE_PRESENT";
    pub const PRES_ACCUMULATIONREGISTER_SELECTION: &str = "basic:IDS_ACCUMREG_SEL_TYPE_PRESENT";
    pub const PRES_BUSINESSPROCESS_LIST: &str = "bp:IDS_BPPROCESS_LIST_TYPE_PRESENT";
    pub const PRES_BUSINESSPROCESS_MANAGER: &str = "bp:IDS_BPPROCESS_MANAGER_TYPE_PRESENT";
    pub const PRES_BUSINESSPROCESS_OBJECT: &str = "bp:IDS_BPPROCESS_OBJECT_TYPE_PRESENT";
    pub const PRES_BUSINESSPROCESS_REF: &str = "bp:IDS_BPPROCESS_REF_TYPE_PRESENT";
    pub const PRES_BUSINESSPROCESS_ROUTEPOINTREF: &str =
        "bp:IDS_BPPROCESSROUTEPOINT_REF_TYPE_PRESENT";
    pub const PRES_BUSINESSPROCESS_SELECTION: &str = "bp:IDS_BPPROCESS_SEL_TYPE_PRESENT";
    pub const PRES_BUSINESSPROCESS_TABULARSECTION: &str =
        "bp:IDS_BPPROCESS_TABULARPART_TYPE_PRESENT";
    pub const PRES_BUSINESSPROCESS_TABULARSECTIONROW: &str =
        "bp:IDS_BPPROCESS_TABULARPARTROW_TYPE_PRESENT";
    pub const PRES_CALCULATIONREGISTER_LIST: &str = "calc:IDS_CALCREG_LIST_TYPE_PRESENT";
    pub const PRES_CALCULATIONREGISTER_MANAGER: &str = "calc:IDS_CALCREG_MANAGER_TYPE_PRESENT";
    pub const PRES_CALCULATIONREGISTER_RECALCS: &str =
        "calc:IDS_CALCREG_RECCALCSMANAGER_TYPE_PRESENT";
    pub const PRES_CALCULATIONREGISTER_RECORD: &str = "calc:IDS_CALCREG_RECORD_TYPE_PRESENT";
    pub const PRES_CALCULATIONREGISTER_RECORDKEY: &str = "calc:IDS_CALCREG_RECORDKEY_TYPE_PRESENT";
    pub const PRES_CALCULATIONREGISTER_RECORDSET: &str = "calc:IDS_CALCREG_RECORDSET_TYPE_PRESENT";
    pub const PRES_CALCULATIONREGISTER_SELECTION: &str = "calc:IDS_CALCREG_SEL_TYPE_PRESENT";
    pub const PRES_CATALOG_LIST: &str = "basic:IDS_REFERENCE_LIST_TYPE_PRESENT";
    pub const PRES_CATALOG_MANAGER: &str = "basic:IDS_REFERENCE_MANAGER_TYPE_PRESENT";
    pub const PRES_CATALOG_OBJECT: &str = "basic:IDS_REFERENCES_OBJECT_TYPE_PRESENT";
    pub const PRES_CATALOG_REF: &str = "basic:IDS_REFERENCE_REF_TYPE_PRESENT";
    pub const PRES_CATALOG_SELECTION: &str = "basic:IDS_REFERENCE_SEL_TYPE_PRESENT";
    pub const PRES_CATALOG_TABULARSECTION: &str = "basic:IDS_REFERENCE_TABULARPART_TYPE_PRESENT";
    pub const PRES_CATALOG_TABULARSECTIONROW: &str =
        "basic:IDS_REFERENCE_TABULARPARTROW_TYPE_PRESENT";
    pub const PRES_CHARTOFACCOUNTS_EXTDIMENSIONTYPES: &str =
        "accnt:IDS_CHART_OF_ACCOUNTS_EXTDIM_TYPE_PRESENT";
    pub const PRES_CHARTOFACCOUNTS_EXTDIMENSIONTYPESROW: &str =
        "accnt:IDS_CHART_OF_ACCOUNTS_EXTDIMROW_TYPE_PRESENT";
    pub const PRES_CHARTOFACCOUNTS_LIST: &str = "accnt:IDS_CHART_OF_ACCOUNTS_LIST_TYPE_PRESENT";
    pub const PRES_CHARTOFACCOUNTS_MANAGER: &str =
        "accnt:IDS_CHART_OF_ACCOUNTS_MANAGER_TYPE_PRESENT";
    pub const PRES_CHARTOFACCOUNTS_OBJECT: &str = "accnt:IDS_CHART_OF_ACCOUNTS_OBJECT_TYPE_PRESENT";
    pub const PRES_CHARTOFACCOUNTS_REF: &str = "accnt:IDS_CHART_OF_ACCOUNTS_REF_TYPE_PRESENT";
    pub const PRES_CHARTOFACCOUNTS_SELECTION: &str = "accnt:IDS_CHART_OF_ACCOUNTS_SEL_TYPE_PRESENT";
    pub const PRES_CHARTOFACCOUNTS_TABULARSECTION: &str =
        "accnt:IDS_CHART_OF_ACCOUNTS_TABULARPART_TYPE_PRESENT";
    pub const PRES_CHARTOFACCOUNTS_TABULARSECTIONROW: &str =
        "accnt:IDS_CHART_OF_ACCOUNTS_TABULARPARTROW_TYPE_PRESENT";
    pub const PRES_CHARTOFCALCULATIONTYPES_BASECALCULATIONTYPES: &str =
        "calc:IDS_CALCKIND_BASECKTABULARPART_TYPE_PRESENT";
    pub const PRES_CHARTOFCALCULATIONTYPES_BASECALCULATIONTYPESROW: &str =
        "calc:IDS_CALCKIND_BASECKTABULARPARTROW_TYPE_PRESENT";
    pub const PRES_CHARTOFCALCULATIONTYPES_DISPLACINGCALCULATIONTYPES: &str =
        "calc:IDS_CALCKIND_DISPLCKTABULARPART_TYPE_PRESENT";
    pub const PRES_CHARTOFCALCULATIONTYPES_DISPLACINGCALCULATIONTYPESROW: &str =
        "calc:IDS_CALCKIND_DISPLCKTABULARPARTROW_TYPE_PRESENT";
    pub const PRES_CHARTOFCALCULATIONTYPES_LEADINGCALCULATIONTYPES: &str =
        "calc:IDS_CALCKIND_LEADINGCKTABULARPART_TYPE_PRESENT";
    pub const PRES_CHARTOFCALCULATIONTYPES_LEADINGCALCULATIONTYPESROW: &str =
        "calc:IDS_CALCKIND_LEADINGCKTABULARPARTROW_TYPE_PRESENT";
    pub const PRES_CHARTOFCALCULATIONTYPES_LIST: &str = "calc:IDS_CALCKIND_LIST_TYPE_PRESENT";
    pub const PRES_CHARTOFCALCULATIONTYPES_MANAGER: &str = "calc:IDS_CALCKIND_MANAGER_TYPE_PRESENT";
    pub const PRES_CHARTOFCALCULATIONTYPES_OBJECT: &str = "calc:IDS_CALCKIND_OBJ_TYPE_PRESENT";
    pub const PRES_CHARTOFCALCULATIONTYPES_REF: &str = "calc:IDS_CALCKIND_REF_TYPE_PRESENT";
    pub const PRES_CHARTOFCALCULATIONTYPES_SELECTION: &str = "calc:IDS_CALCKIND_SEL_TYPE_PRESENT";
    pub const PRES_CHARTOFCALCULATIONTYPES_TABULARSECTION: &str =
        "calc:IDS_CALCKIND_TABULARPART_TYPE_PRESENT";
    pub const PRES_CHARTOFCALCULATIONTYPES_TABULARSECTIONROW: &str =
        "calc:IDS_CALCKIND_TABULARPARTROW_TYPE_PRESENT";
    pub const PRES_CHARTOFCHARACTERISTICTYPES_LIST: &str =
        "basic:IDS_PLANOFCHARACTERISTICKIND_LIST_TYPE_PRESENT";
    pub const PRES_CHARTOFCHARACTERISTICTYPES_MANAGER: &str =
        "basic:IDS_PLANOFCHARACTERISTICKIND_MANAGER_TYPE_PRESENT";
    pub const PRES_CHARTOFCHARACTERISTICTYPES_OBJECT: &str =
        "basic:IDS_PLANOFCHARACTERISTICKIND_OBJECT_TYPE_PRESENT";
    pub const PRES_CHARTOFCHARACTERISTICTYPES_REF: &str =
        "basic:IDS_PLANOFCHARACTERISTICKIND_REF_TYPE_PRESENT";
    pub const PRES_CHARTOFCHARACTERISTICTYPES_SELECTION: &str =
        "basic:IDS_PLANOFCHARACTERISTICKIND_SEL_TYPE_PRESENT";
    pub const PRES_CHARTOFCHARACTERISTICTYPES_TABULARSECTION: &str =
        "basic:IDS_PLANOFCHARACTERISTICKIND_TABULARPART_TYPE_PRESENT";
    pub const PRES_CHARTOFCHARACTERISTICTYPES_TABULARSECTIONROW: &str =
        "basic:IDS_PLANOFCHARACTERISTICKIND_TABULARPARTROW_TYPE_PRESENT";
    pub const PRES_CONSTANT_MANAGER: &str = "basic:IDS_CONST_MANAGER_TYPE_PRESENT";
    pub const PRES_CONSTANT_VALUEKEY: &str = "basic:IDS_CONST_VALUEKEY_TYPE_PRESENT";
    pub const PRES_CONSTANT_VALUEMANAGER: &str = "basic:IDS_CONST_VALUEMANAGER_TYPE_PRESENT";
    pub const PRES_DATAPROCESSOR_MANAGER: &str = "basic:IDS_PROCESSING_MANAGER_TYPE_PRESENT";
    pub const PRES_DATAPROCESSOR_OBJECT: &str = "basic:IDS_PROCESSING_OBJECT_TYPE_PRESENT";
    pub const PRES_DATAPROCESSOR_TABULARSECTION: &str =
        "basic:IDS_PROCESSING_TABULARPART_TYPE_PRESENT";
    pub const PRES_DATAPROCESSOR_TABULARSECTIONROW: &str =
        "basic:IDS_PROCESSING_TABULARPARTROW_TYPE_PRESENT";
    pub const PRES_DOCUMENTJOURNAL_LIST: &str = "basic:IDS_DOCJOURNAL_LIST_TYPE_PRESENT";
    pub const PRES_DOCUMENTJOURNAL_MANAGER: &str = "basic:IDS_DOCJOURNAL_MANAGER_TYPE_PRESENT";
    pub const PRES_DOCUMENTJOURNAL_SELECTION: &str = "basic:IDS_DOCJOURNAL_SEL_TYPE_PRESENT";
    pub const PRES_DOCUMENT_LIST: &str = "basic:IDS_DOCUMENT_LIST_TYPE_PRESENT";
    pub const PRES_DOCUMENT_MANAGER: &str = "basic:IDS_DOCUMENT_MANAGER_TYPE_PRESENT";
    pub const PRES_DOCUMENT_OBJECT: &str = "basic:IDS_DOCUMENT_OBJECT_TYPE_PRESENT";
    pub const PRES_DOCUMENT_REF: &str = "basic:IDS_DOCUMENT_REF_TYPE_PRESENT";
    pub const PRES_DOCUMENT_SELECTION: &str = "basic:IDS_DOCUMENT_SEL_TYPE_PRESENT";
    pub const PRES_DOCUMENT_TABULARSECTION: &str = "basic:IDS_DOCUMENT_TABULARPART_TYPE_PRESENT";
    pub const PRES_DOCUMENT_TABULARSECTIONROW: &str =
        "basic:IDS_DOCUMENT_TABULARPARTROW_TYPE_PRESENT";
    pub const PRES_ENUM_LIST: &str = "basic:IDS_ENUM_LIST_TYPE_PRESENT";
    pub const PRES_ENUM_MANAGER: &str = "basic:IDS_ENUM_MANAGER_TYPE_PRESENT";
    pub const PRES_ENUM_REF: &str = "basic:IDS_ENUM_REF_TYPE_PRESENT";
    pub const PRES_EXCHANGEPLAN_LIST: &str = "backend:IDS_DATAEXCHANGEENDPOINT_LIST_TYPE_PRESENT";
    pub const PRES_EXCHANGEPLAN_MANAGER: &str =
        "backend:IDS_DATAEXCHANGEENDPOINT_MANAGER_TYPE_PRESENT";
    pub const PRES_EXCHANGEPLAN_OBJECT: &str =
        "backend:IDS_DATAEXCHANGEENDPOINTS_OBJECT_TYPE_PRESENT";
    pub const PRES_EXCHANGEPLAN_REF: &str = "backend:IDS_DATAEXCHANGEENDPOINT_REF_TYPE_PRESENT";
    pub const PRES_EXCHANGEPLAN_SELECTION: &str =
        "backend:IDS_DATAEXCHANGEENDPOINT_SEL_TYPE_PRESENT";
    pub const PRES_EXCHANGEPLAN_TABULARSECTION: &str =
        "backend:IDS_DATAEXCHANGEENDPOINT_TABULARPART_TYPE_PRESENT";
    pub const PRES_EXCHANGEPLAN_TABULARSECTIONROW: &str =
        "backend:IDS_DATAEXCHANGEENDPOINT_TABULARPARTROW_TYPE_PRESENT";
    pub const PRES_INFORMATIONREGISTER_LIST: &str = "basic:IDS_INFOREG_LIST_TYPE_PRESENT";
    pub const PRES_INFORMATIONREGISTER_MANAGER: &str = "basic:IDS_INFOREG_MANAGER_TYPE_PRESENT";
    pub const PRES_INFORMATIONREGISTER_RECORD: &str = "basic:IDS_INFOREG_RECORD_TYPE_PRESENT";
    pub const PRES_INFORMATIONREGISTER_RECORDKEY: &str = "basic:IDS_INFOREG_RECORDKEY_TYPE_PRESENT";
    pub const PRES_INFORMATIONREGISTER_RECORDMANAGER: &str =
        "basic:IDS_INFOREG_RECORDMANAGER_TYPE_PRESENT";
    pub const PRES_INFORMATIONREGISTER_RECORDSET: &str = "basic:IDS_INFOREG_RECORDSET_TYPE_PRESENT";
    pub const PRES_INFORMATIONREGISTER_SELECTION: &str = "basic:IDS_INFOREG_SEL_TYPE_PRESENT";
    pub const PRES_REPORT_MANAGER: &str = "basic:IDS_REPORT_MANAGER_TYPE_PRESENT";
    pub const PRES_REPORT_OBJECT: &str = "basic:IDS_REPORT_OBJECT_TYPE_PRESENT";
    pub const PRES_REPORT_TABULARSECTION: &str = "basic:IDS_REPORT_TABULARPART_TYPE_PRESENT";
    pub const PRES_REPORT_TABULARSECTIONROW: &str = "basic:IDS_REPORT_TABULARPARTROW_TYPE_PRESENT";
    pub const PRES_SEQUENCE_MANAGER: &str = "basic:IDS_SEQUENCE_MANAGER_TYPE_PRESENT";
    pub const PRES_SEQUENCE_RECORD: &str = "basic:IDS_SEQUENCE_RECORD_TYPE_PRESENT";
    pub const PRES_SEQUENCE_RECORDSET: &str = "basic:IDS_SEQUENCE_RECORDSET_TYPE_PRESENT";
    pub const PRES_TASK_LIST: &str = "bp:IDS_BPTASK_LIST_TYPE_PRESENT";
    pub const PRES_TASK_MANAGER: &str = "bp:IDS_BPTASK_MANAGER_TYPE_PRESENT";
    pub const PRES_TASK_OBJECT: &str = "bp:IDS_BPTASK_OBJECT_TYPE_PRESENT";
    pub const PRES_TASK_REF: &str = "bp:IDS_BPTASK_REF_TYPE_PRESENT";
    pub const PRES_TASK_SELECTION: &str = "bp:IDS_BPTASK_SEL_TYPE_PRESENT";
    pub const PRES_TASK_TABULARSECTION: &str = "bp:IDS_BPTASK_TABULARPART_TYPE_PRESENT";
    pub const PRES_TASK_TABULARSECTIONROW: &str = "bp:IDS_BPTASK_TABULARPARTROW_TYPE_PRESENT";
    pub const RECORD_ACTIVITY: &str = "backend:IDS_ERR_RECORD_ACTIVE_NOT_CONGRUENT";
    pub const RECORD_INVALID: &str = "backend:IDS_DBERROR_TEST_VALID";
    pub const RECORD_KEY_NOT_UNIQUE: &str = "backend:IDS_DBERROR_UNIQUE";
    pub const RECORD_LINE_NUMBER: &str = "backend:IDS_RECORDLINENO_PRESENT";
    pub const RECORD_LOCKING: &str = "backend:IDS_DBERROR_RECORDLOCKING";
    pub const RECORD_OUTSIDE_FILTER: &str = "backend:IDS_FIELD_VALUE_DISABLED_BY_SELECT_CONDITIONS";
    pub const RECORD_VALUE_NOT_FILLED: &str = "backend:IDS_RS_VALUE_NOT_FILLED";
    pub const REFERENCE_CANT_DELETE: &str = "basic:IDS_REFERENCE_CANTDELETE";
    pub const REFERENCE_CANT_POST: &str = "basic:IDS_REFERENCE_CANTPOSTING";
    pub const REFERENCE_CANT_SAVE: &str = "basic:IDS_REFERENCE_CANTSAVE";
    pub const REFERENCE_CANT_UNPOST: &str = "basic:IDS_REFERENCE_CANTUNPOSTING";
    pub const REF_NOT_UNIQUE: &str = "backend:IDS_DBERROR_REFISNOTUNIQUE";
    pub const REF_NOT_UNIQUE_TABLE: &str = "backend:IDS_SDBLERR_REFSELFISNTUNIQUE";
    pub const SAFE_MODE: &str = "core85:IDS_ERROR_SAFEMODE";
    pub const SEARCH_LIST_BEYOND_LIMITS: &str = "backend:IDS_ERR_SEARCH_LIST_BEYOND_LIMITS";
    pub const SEQUENCE_CLASS: &str = "basic:IDS_SEQUENCE_MDCLASS";
    pub const SESSION_PARAMS_TYPE: &str = "backend:IDS_SESSIONPARAMS_MANAGER_TYPE_PRESENT";
    pub const SESSION_PARAM_NOT_INITIALIZED: &str = "backend:IDS_SESSION_PARAM_NOT_INITIALIZED";
    pub const SETTINGS_BAD_FORMAT: &str = "mngcore:IDS_ERR_SETTINGSSTORAGE_BADSETTINGSFORMAT";
    pub const SETTINGS_BAD_KEY: &str = "mngcore:IDS_ERR_SETTINGSSTORAGE_BADKEY";
    pub const SETTINGS_KEY_TOO_LONG: &str = "backend:IDS_ERR_SETTINGSSTORAGE_KEYTOOLONG";
    pub const SETTINGS_NO_DEFAULTS: &str =
        "mngcore:IDS_ERR_SETTINGSSTORAGE_STORAGEDOESNTSUPPORTDEFAULTSETTINGS";
    pub const SETTINGS_OUT_OF_SELECTION: &str = "mngcore:IDS_ERR_SETTINGSSTORAGE_RANGE";
    pub const TABLE_NOT_FILLED: &str = "backend:IDS_TP_NOT_FILLED";
    pub const TABLE_VALUE_NOT_FILLED: &str = "backend:IDS_TP_VALUE_NOT_FILLED";
    pub const TRANSACTION_NOT_ACTIVE: &str = "backend:IDS_ERR_TRANSNOTACTIVE";
    pub const TRANSACTION_POISONED: &str = "backend:IDS_DBERROR_TXNPREERROR";
    pub const TYPE_MISMATCH: &str = "core85:IDS_PROPERTY_TYPE_MISMATCH";
    pub const VALUE_NOT_FILLED: &str = "backend:IDS_VALUE_NOT_FILLED";
    pub const WRITE_ERROR: &str = "backend:IDS_DBERROR_WRITE";
    pub const WRONG_ATTRIBUTE: &str = "basic:IDS_WRONG_PARAMETER_FLDNAME";
    pub const WRONG_SEPARATORS: &str = "backend:IDS_SDBLERR_WRONGSEPARATORS";
    pub const WRONG_SEPARATORS_VALUES: &str = "backend:IDS_SDBLERR_WRONGSEPARATORSVALUES";
    pub const XML_DATA_CONVERSION: &str = "xml2:IDS_XMLERR_DATACONVERSION";
}

pub(crate) static TYPE_PRESENTATIONS: &[(&str, &str, &str)] = &[
    (
        "AccountingRegister",
        "ExtDimensions",
        "accnt:IDS_ACCNTREG_EXTDIMCOLLECTION_TYPE_PRESENT",
    ),
    (
        "AccountingRegister",
        "List",
        "accnt:IDS_ACCNTREG_LIST_TYPE_PRESENT",
    ),
    (
        "AccountingRegister",
        "Manager",
        "accnt:IDS_ACCNTREG_MANAGER_TYPE_PRESENT",
    ),
    (
        "AccountingRegister",
        "Record",
        "accnt:IDS_ACCNTREG_RECORD_TYPE_PRESENT",
    ),
    (
        "AccountingRegister",
        "RecordKey",
        "accnt:IDS_ACCNTREG_RECORDKEY_TYPE_PRESENT",
    ),
    (
        "AccountingRegister",
        "RecordSet",
        "accnt:IDS_ACCNTREG_RECORDSET_TYPE_PRESENT",
    ),
    (
        "AccountingRegister",
        "Selection",
        "accnt:IDS_ACCNTREG_SEL_TYPE_PRESENT",
    ),
    (
        "AccumulationRegister",
        "List",
        "basic:IDS_ACCUMREG_LIST_TYPE_PRESENT",
    ),
    (
        "AccumulationRegister",
        "Manager",
        "basic:IDS_ACCUMREG_MANAGER_TYPE_PRESENT",
    ),
    (
        "AccumulationRegister",
        "Record",
        "basic:IDS_ACCUMREG_RECORD_TYPE_PRESENT",
    ),
    (
        "AccumulationRegister",
        "RecordKey",
        "basic:IDS_ACCUMREG_RECORDKEY_TYPE_PRESENT",
    ),
    (
        "AccumulationRegister",
        "RecordSet",
        "basic:IDS_ACCUMREG_RECORDSET_TYPE_PRESENT",
    ),
    (
        "AccumulationRegister",
        "Selection",
        "basic:IDS_ACCUMREG_SEL_TYPE_PRESENT",
    ),
    (
        "BusinessProcess",
        "List",
        "bp:IDS_BPPROCESS_LIST_TYPE_PRESENT",
    ),
    (
        "BusinessProcess",
        "Manager",
        "bp:IDS_BPPROCESS_MANAGER_TYPE_PRESENT",
    ),
    (
        "BusinessProcess",
        "Object",
        "bp:IDS_BPPROCESS_OBJECT_TYPE_PRESENT",
    ),
    (
        "BusinessProcess",
        "Ref",
        "bp:IDS_BPPROCESS_REF_TYPE_PRESENT",
    ),
    (
        "BusinessProcess",
        "RoutePointRef",
        "bp:IDS_BPPROCESSROUTEPOINT_REF_TYPE_PRESENT",
    ),
    (
        "BusinessProcess",
        "Selection",
        "bp:IDS_BPPROCESS_SEL_TYPE_PRESENT",
    ),
    (
        "BusinessProcess",
        "TabularSection",
        "bp:IDS_BPPROCESS_TABULARPART_TYPE_PRESENT",
    ),
    (
        "BusinessProcess",
        "TabularSectionRow",
        "bp:IDS_BPPROCESS_TABULARPARTROW_TYPE_PRESENT",
    ),
    (
        "CalculationRegister",
        "List",
        "calc:IDS_CALCREG_LIST_TYPE_PRESENT",
    ),
    (
        "CalculationRegister",
        "Manager",
        "calc:IDS_CALCREG_MANAGER_TYPE_PRESENT",
    ),
    (
        "CalculationRegister",
        "Recalcs",
        "calc:IDS_CALCREG_RECCALCSMANAGER_TYPE_PRESENT",
    ),
    (
        "CalculationRegister",
        "Record",
        "calc:IDS_CALCREG_RECORD_TYPE_PRESENT",
    ),
    (
        "CalculationRegister",
        "RecordKey",
        "calc:IDS_CALCREG_RECORDKEY_TYPE_PRESENT",
    ),
    (
        "CalculationRegister",
        "RecordSet",
        "calc:IDS_CALCREG_RECORDSET_TYPE_PRESENT",
    ),
    (
        "CalculationRegister",
        "Selection",
        "calc:IDS_CALCREG_SEL_TYPE_PRESENT",
    ),
    ("Catalog", "List", "basic:IDS_REFERENCE_LIST_TYPE_PRESENT"),
    (
        "Catalog",
        "Manager",
        "basic:IDS_REFERENCE_MANAGER_TYPE_PRESENT",
    ),
    (
        "Catalog",
        "Object",
        "basic:IDS_REFERENCES_OBJECT_TYPE_PRESENT",
    ),
    ("Catalog", "Ref", "basic:IDS_REFERENCE_REF_TYPE_PRESENT"),
    (
        "Catalog",
        "Selection",
        "basic:IDS_REFERENCE_SEL_TYPE_PRESENT",
    ),
    (
        "Catalog",
        "TabularSection",
        "basic:IDS_REFERENCE_TABULARPART_TYPE_PRESENT",
    ),
    (
        "Catalog",
        "TabularSectionRow",
        "basic:IDS_REFERENCE_TABULARPARTROW_TYPE_PRESENT",
    ),
    (
        "ChartOfAccounts",
        "ExtDimensionTypes",
        "accnt:IDS_CHART_OF_ACCOUNTS_EXTDIM_TYPE_PRESENT",
    ),
    (
        "ChartOfAccounts",
        "ExtDimensionTypesRow",
        "accnt:IDS_CHART_OF_ACCOUNTS_EXTDIMROW_TYPE_PRESENT",
    ),
    (
        "ChartOfAccounts",
        "List",
        "accnt:IDS_CHART_OF_ACCOUNTS_LIST_TYPE_PRESENT",
    ),
    (
        "ChartOfAccounts",
        "Manager",
        "accnt:IDS_CHART_OF_ACCOUNTS_MANAGER_TYPE_PRESENT",
    ),
    (
        "ChartOfAccounts",
        "Object",
        "accnt:IDS_CHART_OF_ACCOUNTS_OBJECT_TYPE_PRESENT",
    ),
    (
        "ChartOfAccounts",
        "Ref",
        "accnt:IDS_CHART_OF_ACCOUNTS_REF_TYPE_PRESENT",
    ),
    (
        "ChartOfAccounts",
        "Selection",
        "accnt:IDS_CHART_OF_ACCOUNTS_SEL_TYPE_PRESENT",
    ),
    (
        "ChartOfAccounts",
        "TabularSection",
        "accnt:IDS_CHART_OF_ACCOUNTS_TABULARPART_TYPE_PRESENT",
    ),
    (
        "ChartOfAccounts",
        "TabularSectionRow",
        "accnt:IDS_CHART_OF_ACCOUNTS_TABULARPARTROW_TYPE_PRESENT",
    ),
    (
        "ChartOfCalculationTypes",
        "BaseCalculationTypes",
        "calc:IDS_CALCKIND_BASECKTABULARPART_TYPE_PRESENT",
    ),
    (
        "ChartOfCalculationTypes",
        "BaseCalculationTypesRow",
        "calc:IDS_CALCKIND_BASECKTABULARPARTROW_TYPE_PRESENT",
    ),
    (
        "ChartOfCalculationTypes",
        "DisplacingCalculationTypes",
        "calc:IDS_CALCKIND_DISPLCKTABULARPART_TYPE_PRESENT",
    ),
    (
        "ChartOfCalculationTypes",
        "DisplacingCalculationTypesRow",
        "calc:IDS_CALCKIND_DISPLCKTABULARPARTROW_TYPE_PRESENT",
    ),
    (
        "ChartOfCalculationTypes",
        "LeadingCalculationTypes",
        "calc:IDS_CALCKIND_LEADINGCKTABULARPART_TYPE_PRESENT",
    ),
    (
        "ChartOfCalculationTypes",
        "LeadingCalculationTypesRow",
        "calc:IDS_CALCKIND_LEADINGCKTABULARPARTROW_TYPE_PRESENT",
    ),
    (
        "ChartOfCalculationTypes",
        "List",
        "calc:IDS_CALCKIND_LIST_TYPE_PRESENT",
    ),
    (
        "ChartOfCalculationTypes",
        "Manager",
        "calc:IDS_CALCKIND_MANAGER_TYPE_PRESENT",
    ),
    (
        "ChartOfCalculationTypes",
        "Object",
        "calc:IDS_CALCKIND_OBJ_TYPE_PRESENT",
    ),
    (
        "ChartOfCalculationTypes",
        "Ref",
        "calc:IDS_CALCKIND_REF_TYPE_PRESENT",
    ),
    (
        "ChartOfCalculationTypes",
        "Selection",
        "calc:IDS_CALCKIND_SEL_TYPE_PRESENT",
    ),
    (
        "ChartOfCalculationTypes",
        "TabularSection",
        "calc:IDS_CALCKIND_TABULARPART_TYPE_PRESENT",
    ),
    (
        "ChartOfCalculationTypes",
        "TabularSectionRow",
        "calc:IDS_CALCKIND_TABULARPARTROW_TYPE_PRESENT",
    ),
    (
        "ChartOfCharacteristicTypes",
        "List",
        "basic:IDS_PLANOFCHARACTERISTICKIND_LIST_TYPE_PRESENT",
    ),
    (
        "ChartOfCharacteristicTypes",
        "Manager",
        "basic:IDS_PLANOFCHARACTERISTICKIND_MANAGER_TYPE_PRESENT",
    ),
    (
        "ChartOfCharacteristicTypes",
        "Object",
        "basic:IDS_PLANOFCHARACTERISTICKIND_OBJECT_TYPE_PRESENT",
    ),
    (
        "ChartOfCharacteristicTypes",
        "Ref",
        "basic:IDS_PLANOFCHARACTERISTICKIND_REF_TYPE_PRESENT",
    ),
    (
        "ChartOfCharacteristicTypes",
        "Selection",
        "basic:IDS_PLANOFCHARACTERISTICKIND_SEL_TYPE_PRESENT",
    ),
    (
        "ChartOfCharacteristicTypes",
        "TabularSection",
        "basic:IDS_PLANOFCHARACTERISTICKIND_TABULARPART_TYPE_PRESENT",
    ),
    (
        "ChartOfCharacteristicTypes",
        "TabularSectionRow",
        "basic:IDS_PLANOFCHARACTERISTICKIND_TABULARPARTROW_TYPE_PRESENT",
    ),
    (
        "Constant",
        "Manager",
        "basic:IDS_CONST_MANAGER_TYPE_PRESENT",
    ),
    (
        "Constant",
        "ValueKey",
        "basic:IDS_CONST_VALUEKEY_TYPE_PRESENT",
    ),
    (
        "Constant",
        "ValueManager",
        "basic:IDS_CONST_VALUEMANAGER_TYPE_PRESENT",
    ),
    (
        "DataProcessor",
        "Manager",
        "basic:IDS_PROCESSING_MANAGER_TYPE_PRESENT",
    ),
    (
        "DataProcessor",
        "Object",
        "basic:IDS_PROCESSING_OBJECT_TYPE_PRESENT",
    ),
    (
        "DataProcessor",
        "TabularSection",
        "basic:IDS_PROCESSING_TABULARPART_TYPE_PRESENT",
    ),
    (
        "DataProcessor",
        "TabularSectionRow",
        "basic:IDS_PROCESSING_TABULARPARTROW_TYPE_PRESENT",
    ),
    ("Document", "List", "basic:IDS_DOCUMENT_LIST_TYPE_PRESENT"),
    (
        "Document",
        "Manager",
        "basic:IDS_DOCUMENT_MANAGER_TYPE_PRESENT",
    ),
    (
        "Document",
        "Object",
        "basic:IDS_DOCUMENT_OBJECT_TYPE_PRESENT",
    ),
    ("Document", "Ref", "basic:IDS_DOCUMENT_REF_TYPE_PRESENT"),
    (
        "Document",
        "Selection",
        "basic:IDS_DOCUMENT_SEL_TYPE_PRESENT",
    ),
    (
        "Document",
        "TabularSection",
        "basic:IDS_DOCUMENT_TABULARPART_TYPE_PRESENT",
    ),
    (
        "Document",
        "TabularSectionRow",
        "basic:IDS_DOCUMENT_TABULARPARTROW_TYPE_PRESENT",
    ),
    (
        "DocumentJournal",
        "List",
        "basic:IDS_DOCJOURNAL_LIST_TYPE_PRESENT",
    ),
    (
        "DocumentJournal",
        "Manager",
        "basic:IDS_DOCJOURNAL_MANAGER_TYPE_PRESENT",
    ),
    (
        "DocumentJournal",
        "Selection",
        "basic:IDS_DOCJOURNAL_SEL_TYPE_PRESENT",
    ),
    ("Enum", "List", "basic:IDS_ENUM_LIST_TYPE_PRESENT"),
    ("Enum", "Manager", "basic:IDS_ENUM_MANAGER_TYPE_PRESENT"),
    ("Enum", "Ref", "basic:IDS_ENUM_REF_TYPE_PRESENT"),
    (
        "ExchangePlan",
        "List",
        "backend:IDS_DATAEXCHANGEENDPOINT_LIST_TYPE_PRESENT",
    ),
    (
        "ExchangePlan",
        "Manager",
        "backend:IDS_DATAEXCHANGEENDPOINT_MANAGER_TYPE_PRESENT",
    ),
    (
        "ExchangePlan",
        "Object",
        "backend:IDS_DATAEXCHANGEENDPOINTS_OBJECT_TYPE_PRESENT",
    ),
    (
        "ExchangePlan",
        "Ref",
        "backend:IDS_DATAEXCHANGEENDPOINT_REF_TYPE_PRESENT",
    ),
    (
        "ExchangePlan",
        "Selection",
        "backend:IDS_DATAEXCHANGEENDPOINT_SEL_TYPE_PRESENT",
    ),
    (
        "ExchangePlan",
        "TabularSection",
        "backend:IDS_DATAEXCHANGEENDPOINT_TABULARPART_TYPE_PRESENT",
    ),
    (
        "ExchangePlan",
        "TabularSectionRow",
        "backend:IDS_DATAEXCHANGEENDPOINT_TABULARPARTROW_TYPE_PRESENT",
    ),
    (
        "InformationRegister",
        "List",
        "basic:IDS_INFOREG_LIST_TYPE_PRESENT",
    ),
    (
        "InformationRegister",
        "Manager",
        "basic:IDS_INFOREG_MANAGER_TYPE_PRESENT",
    ),
    (
        "InformationRegister",
        "Record",
        "basic:IDS_INFOREG_RECORD_TYPE_PRESENT",
    ),
    (
        "InformationRegister",
        "RecordKey",
        "basic:IDS_INFOREG_RECORDKEY_TYPE_PRESENT",
    ),
    (
        "InformationRegister",
        "RecordManager",
        "basic:IDS_INFOREG_RECORDMANAGER_TYPE_PRESENT",
    ),
    (
        "InformationRegister",
        "RecordSet",
        "basic:IDS_INFOREG_RECORDSET_TYPE_PRESENT",
    ),
    (
        "InformationRegister",
        "Selection",
        "basic:IDS_INFOREG_SEL_TYPE_PRESENT",
    ),
    ("Report", "Manager", "basic:IDS_REPORT_MANAGER_TYPE_PRESENT"),
    ("Report", "Object", "basic:IDS_REPORT_OBJECT_TYPE_PRESENT"),
    (
        "Report",
        "TabularSection",
        "basic:IDS_REPORT_TABULARPART_TYPE_PRESENT",
    ),
    (
        "Report",
        "TabularSectionRow",
        "basic:IDS_REPORT_TABULARPARTROW_TYPE_PRESENT",
    ),
    (
        "Sequence",
        "Manager",
        "basic:IDS_SEQUENCE_MANAGER_TYPE_PRESENT",
    ),
    (
        "Sequence",
        "Record",
        "basic:IDS_SEQUENCE_RECORD_TYPE_PRESENT",
    ),
    (
        "Sequence",
        "RecordSet",
        "basic:IDS_SEQUENCE_RECORDSET_TYPE_PRESENT",
    ),
    ("Task", "List", "bp:IDS_BPTASK_LIST_TYPE_PRESENT"),
    ("Task", "Manager", "bp:IDS_BPTASK_MANAGER_TYPE_PRESENT"),
    ("Task", "Object", "bp:IDS_BPTASK_OBJECT_TYPE_PRESENT"),
    ("Task", "Ref", "bp:IDS_BPTASK_REF_TYPE_PRESENT"),
    ("Task", "Selection", "bp:IDS_BPTASK_SEL_TYPE_PRESENT"),
    (
        "Task",
        "TabularSection",
        "bp:IDS_BPTASK_TABULARPART_TYPE_PRESENT",
    ),
    (
        "Task",
        "TabularSectionRow",
        "bp:IDS_BPTASK_TABULARPARTROW_TYPE_PRESENT",
    ),
];
